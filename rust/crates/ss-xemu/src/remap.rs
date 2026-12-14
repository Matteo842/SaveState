//! FATX remap: when the backup's clusters are used by other data on the
//! target disk, the title goes to free clusters instead, with its directory
//! entries and FAT chains rewritten. Port of 3.x `xemu_lab/remap.py`.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{Error, Result};
use crate::fatx::{DIRENT_END, DIRENT_SIZE, DirectoryEntry, MAX_NAME, Volume, casefold};
use crate::qcow2::BlockDevice;
use crate::xbsv::GameBackup;

/// Guest writes of a remapped restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemapPlan {
    pub pending: Vec<(u64, Vec<u8>)>,
    /// Old cluster to new cluster, by old cluster.
    pub cluster_map: BTreeMap<u64, u64>,
    pub title_dirent_offset: u64,
    pub game_first_cluster: u64,
}

fn remap_error(message: impl Into<String>) -> Error {
    Error::Remap(message.into())
}

/// True when the backup can go back at the same clusters: each of them is
/// free on the target, or already belongs to the same title.
///
/// # Errors
/// A different FATX geometry, no data clusters, or the target FAT cannot
/// be read.
pub fn same_guest_possible(
    backup: &GameBackup,
    volume: &Volume,
    device: &mut dyn BlockDevice,
) -> Result<bool> {
    check_geometry(backup, volume)?;
    let clusters: BTreeSet<u64> = backup
        .data_chunks
        .iter()
        .map(|chunk| chunk.cluster)
        .collect();
    if clusters.is_empty() {
        return Err(remap_error("Backup has no data clusters"));
    }
    let title_clusters = volume.collect_title_clusters(device, &backup.title_id)?;
    // Every cluster is checked (no early return), as 3.x lists all collisions.
    let mut colliding = false;
    for cluster in clusters {
        if volume.is_cluster_free(device, cluster)? || title_clusters.contains(&cluster) {
            continue;
        }
        colliding = true;
    }
    Ok(!colliding)
}

fn check_geometry(backup: &GameBackup, volume: &Volume) -> Result<()> {
    if u64::from(backup.fatx_cluster_size) != volume.header.cluster_size {
        return Err(remap_error(format!(
            "Backup fatx_cluster_size ({}) != target ({})",
            backup.fatx_cluster_size, volume.header.cluster_size
        )));
    }
    if u64::from(backup.fat_entry_size) != volume.header.fat_entry_size {
        return Err(remap_error(format!(
            "Backup fat_entry_size ({}) != target ({})",
            backup.fat_entry_size, volume.header.fat_entry_size
        )));
    }
    Ok(())
}

/// Python bytearray slice assignment `data[start:end] = new`.
pub(crate) fn splice(data: &mut Vec<u8>, start: usize, end: usize, new: &[u8]) {
    let start = start.min(data.len());
    let end = end.clamp(start, data.len());
    data.splice(start..end, new.iter().copied());
}

/// Picks free clusters on the target and builds the guest writes.
///
/// # Errors
/// Not enough free clusters, no `UDATA`, a full `UDATA`, or a backup whose
/// chains or title entry do not add up.
#[allow(clippy::too_many_lines)] // One 3.x function, kept step by step in its order.
pub fn build_remap_plan(
    backup: &GameBackup,
    volume: &Volume,
    device: &mut dyn BlockDevice,
) -> Result<RemapPlan> {
    let old_clusters: BTreeSet<u64> = backup
        .data_chunks
        .iter()
        .map(|chunk| chunk.cluster)
        .collect();
    if old_clusters.is_empty() {
        return Err(remap_error("Backup has no data clusters"));
    }
    // Last chunk wins for a repeated cluster, as a Python dict.
    let mut payloads = BTreeMap::new();
    let mut old_offsets = BTreeMap::new();
    for chunk in &backup.data_chunks {
        payloads.insert(chunk.cluster, chunk.payload.as_slice());
        old_offsets.insert(chunk.cluster, chunk.guest_offset);
    }

    let new_clusters = match volume.find_free_clusters(device, old_clusters.len() as u64) {
        Ok(found) => found,
        Err(Error::FatxBounds(message)) => return Err(remap_error(message)),
        Err(other) => return Err(other),
    };
    let cluster_map: BTreeMap<u64, u64> = old_clusters.iter().copied().zip(new_clusters).collect();

    let fat_values = parse_fat_values(backup)?;
    let (title_raw, title_old_first) = extract_title_dirent(backup)?;
    let Some(&title_new_first) = cluster_map.get(&title_old_first) else {
        return Err(remap_error(format!(
            "Title ID first_cluster ({title_old_first}) missing from backup data_chunks"
        )));
    };
    let title_dirent = patch_first_cluster(&title_raw, title_new_first)?;

    let root = volume.header.root_dir_first_cluster;
    let udata = volume
        .find_child(device, root, "UDATA")?
        .filter(DirectoryEntry::is_directory)
        .ok_or_else(|| remap_error("UDATA missing on target: remap impossible"))?;

    let mut existing = volume.find_child(device, udata.first_cluster, &backup.title_id)?;
    if existing.is_none() {
        existing =
            volume.find_child(device, udata.first_cluster, &backup.title_id.to_uppercase())?;
    }
    let title_slot = if let Some(existing) = existing {
        // Same title: its entry is replaced; its old clusters stay used
        // but unreachable (as in 3.x: safe, wastes space).
        existing.guest_offset
    } else {
        match volume.find_directory_slot(device, udata.first_cluster) {
            Ok((slot, _)) => slot,
            Err(Error::FatxBounds(message)) => return Err(remap_error(message)),
            Err(other) => return Err(other),
        }
    };

    let mut pending = Vec::new();
    let chunk_size = volume.header.cluster_size;
    let title_offset = title_dirent_offset(backup)?;
    for &old_cluster in &old_clusters {
        let mut payload = payloads[&old_cluster].to_vec();
        let old_base = old_offsets[&old_cluster];
        for (guest_offset, raw) in &backup.directory_entries {
            let guest_offset = *guest_offset;
            if !(old_base <= guest_offset && guest_offset < old_base + chunk_size) {
                continue;
            }
            if guest_offset == title_offset {
                continue;
            }
            let name_len = raw.first().copied().unwrap_or(0);
            if !(1..=MAX_NAME).contains(&name_len) {
                continue;
            }
            let old_first = le_u32_at(raw, 44)?;
            let new_first = cluster_map.get(&old_first).copied().unwrap_or(old_first);
            let patched = patch_first_cluster(raw, new_first)?;
            let relative = usize::try_from(guest_offset - old_base).unwrap_or(usize::MAX);
            splice(
                &mut payload,
                relative,
                relative.saturating_add(64),
                &patched,
            );
        }
        pending.push((volume.cluster_offset(cluster_map[&old_cluster])?, payload));
    }

    let end_of_chain = volume.header.last_cluster_marker();
    for (&old_cluster, &new_cluster) in &cluster_map {
        let Some(&old_next) = fat_values.get(&old_cluster) else {
            return Err(remap_error(format!(
                "FAT value missing in backup for cluster {old_cluster}"
            )));
        };
        let new_next = if old_next >= volume.header.end_of_chain_start() || old_next == 0 {
            end_of_chain
        } else {
            *cluster_map.get(&old_next).ok_or_else(|| {
                remap_error(format!(
                    "FAT next {old_next} outside remapped set (from cluster {old_cluster})"
                ))
            })?
        };
        pending.push((
            volume.fat_entry_offset(new_cluster)?,
            volume.encode_fat_entry(new_next)?,
        ));
    }

    pending.push((title_slot, title_dirent));
    append_end_marker(volume, device, title_slot, &mut pending);

    Ok(RemapPlan {
        pending,
        cluster_map,
        title_dirent_offset: title_slot,
        game_first_cluster: title_new_first,
    })
}

fn le_u32_at(raw: &[u8], at: usize) -> Result<u64> {
    let bytes = raw
        .get(at..at + 4)
        .ok_or_else(|| Error::Value("unpack_from requires a buffer of at least 48 bytes".into()))?;
    Ok(u64::from(u32::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3],
    ])))
}

fn entry_name(raw: &[u8]) -> Option<String> {
    let name_len = usize::from(*raw.first()?);
    if !(1..=usize::from(MAX_NAME)).contains(&name_len) {
        return None;
    }
    let end = (2 + name_len).min(raw.len());
    Some(
        raw.get(2..end)?
            .iter()
            .map(|&byte| char::from(byte))
            .collect(),
    )
}

fn title_dirent_offset(backup: &GameBackup) -> Result<u64> {
    let (raw, _) = extract_title_dirent(backup)?;
    backup
        .directory_entries
        .iter()
        .find(|(_, entry)| *entry == raw)
        .map(|(offset, _)| *offset)
        .ok_or_else(|| remap_error("Title ID dirent offset not found"))
}

/// The title's own entry, `(guest offset, raw)`: the one in `UDATA`, so
/// outside the backed-up data clusters.
pub(crate) fn own_title_entry(backup: &GameBackup) -> Option<&(u64, Vec<u8>)> {
    let wanted = casefold(&backup.title_id);
    let in_data = |guest_offset: u64| {
        backup.data_chunks.iter().any(|chunk| {
            chunk.guest_offset <= guest_offset
                && guest_offset < chunk.guest_offset + chunk.payload.len() as u64
        })
    };
    backup.directory_entries.iter().find(|(offset, raw)| {
        entry_name(raw).is_some_and(|name| casefold(&name) == wanted) && !in_data(*offset)
    })
}

/// The title's own entry (in `UDATA`, so outside the backed-up data
/// clusters) and its first cluster.
fn extract_title_dirent(backup: &GameBackup) -> Result<(Vec<u8>, u64)> {
    let wanted = casefold(&backup.title_id);
    let named = |raw: &[u8]| entry_name(raw).is_some_and(|name| casefold(&name) == wanted);

    if let Some((_, raw)) = own_title_entry(backup) {
        return Ok((raw.clone(), le_u32_at(raw, 44)?));
    }
    // Fallback: the first entry with the title's name.
    if let Some((_, raw)) = backup.directory_entries.iter().find(|(_, raw)| named(raw)) {
        return Ok((raw.clone(), le_u32_at(raw, 44)?));
    }
    Err(remap_error(format!(
        "Directory entry for Title ID {} missing from backup",
        backup.title_id
    )))
}

fn patch_first_cluster(raw: &[u8], first_cluster: u64) -> Result<Vec<u8>> {
    if raw.len() as u64 != DIRENT_SIZE {
        return Err(remap_error("Directory entry is not 64 bytes"));
    }
    let value =
        u32::try_from(first_cluster).map_err(|_| Error::Value("argument out of range".into()))?;
    let mut out = raw.to_vec();
    out[44..48].copy_from_slice(&value.to_le_bytes());
    Ok(out)
}

fn parse_fat_values(backup: &GameBackup) -> Result<BTreeMap<u64, u64>> {
    let mut values = BTreeMap::new();
    let entry_size = usize::try_from(backup.fat_entry_size).unwrap_or(usize::MAX);
    for run in &backup.fat_runs {
        if entry_size == 0 {
            return Err(Error::Value("integer division or modulo by zero".into()));
        }
        if run.blob.len() % entry_size != 0 {
            return Err(remap_error("fat_run length is not aligned"));
        }
        for (index, bytes) in run.blob.chunks_exact(entry_size).enumerate() {
            let value = bytes
                .iter()
                .rev()
                .fold(0u64, |value, &byte| (value << 8) | u64::from(byte));
            values.insert(run.first_cluster + index as u64, value);
        }
    }
    Ok(values)
}

/// When the title went into the end-marker slot, the next slot of the same
/// directory cluster becomes the end marker.
fn append_end_marker(
    volume: &Volume,
    device: &mut dyn BlockDevice,
    title_slot: u64,
    pending: &mut Vec<(u64, Vec<u8>)>,
) {
    let Ok(raw) = device.read_at(title_slot, 1) else {
        return;
    };
    if raw.first() != Some(&DIRENT_END) {
        return;
    }
    let next_offset = title_slot + DIRENT_SIZE;
    let title_cluster = volume.cluster_for_offset(title_slot);
    if title_cluster.is_none() || volume.cluster_for_offset(next_offset) != title_cluster {
        return;
    }
    let mut end = vec![0u8; 64];
    end[0] = DIRENT_END;
    pending.push((next_offset, end));
}
