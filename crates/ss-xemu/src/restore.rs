//! Per-title restore onto the live xemu disk, with undo. Port of 3.x
//! `xemu_lab/restore.py` with the options SaveState uses: allocation on,
//! read-back verification on, automatic choice between same-guest and
//! remap.
//!
//! Steps: plan (writes nothing), free-space check, undo data (the guest
//! bytes about to change and the QCOW2 metadata), writes, verification
//! (every byte read back, the title listed, the other titles still
//! listed). Any failure after the first write puts the metadata and the
//! old bytes back.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::fatx::{DIRENT_END, DIRENT_NEVER_USED, DIRENT_SIZE, DirectoryEntry, Volume, region};
use crate::host::HostFile;
use crate::qcow2::{BlockDevice, HostCheckpoint, Qcow2};
use crate::remap::{build_remap_plan, own_title_entry, same_guest_possible, splice};
use crate::xbsv::GameBackup;

/// How the backup went back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreMode {
    /// At the same guest offsets as on the source disk.
    SameGuest,
    /// On free clusters, with directory entries and FAT rewritten.
    Remap,
}

impl RestoreMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SameGuest => "same-guest",
            Self::Remap => "remap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReport {
    pub target_path: PathBuf,
    pub title_id: String,
    pub directory_entries: usize,
    pub fat_bytes: u64,
    pub data_clusters: usize,
    pub verified: bool,
    pub clusters_allocated: u64,
    pub host_bytes_grown: u64,
    pub allocate_used: bool,
    pub envelopes_written: u64,
    pub mode: RestoreMode,
    pub clusters_remapped: usize,
    pub rolled_back: bool,
    pub peer_titles_verified: usize,
}

/// What the restore needs from outside.
pub struct RestoreOptions<'a> {
    /// Free bytes on the disk that holds the image. Asked only when the
    /// image has to grow.
    pub available_space: &'a mut dyn FnMut() -> io::Result<u64>,
    /// Test hook: fail at the last verification step with this message, to
    /// check the undo against 3.x.
    #[doc(hidden)]
    pub fail_at_last_check: Option<String>,
}

struct Plan {
    pending: Vec<(u64, Vec<u8>)>,
    mode: RestoreMode,
    clusters_remapped: usize,
    use_envelopes: bool,
    peer_title_ids: BTreeSet<String>,
}

fn restore_error(message: impl Into<String>) -> Error {
    Error::Restore(message.into())
}

/// Checks done before touching the disk in 3.x `safe_restore_backup_to_path`
/// (except "xemu is closed", which the caller checks): the image exists and
/// is not read-only.
///
/// # Errors
/// [`Error::Safety`] with the 3.x message.
pub fn check_target_writable(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(Error::Safety(format!("HDD missing: {}", path.display())));
    }
    let writable = path
        .metadata()
        .is_ok_and(|metadata| !metadata.permissions().readonly());
    if !writable {
        return Err(Error::Safety(format!(
            "HDD not writable (read-only?): {}",
            path.display()
        )));
    }
    Ok(())
}

/// The 3.x refusal when xemu is running, for the caller's process check.
pub fn xemu_running_error(process_names: &[String]) -> Error {
    let names: BTreeSet<&str> = process_names.iter().map(String::as_str).collect();
    Error::Safety(format!(
        "xemu appears to be running ({}). Close it before copying or writing the HDD.",
        names.into_iter().collect::<Vec<_>>().join(", ")
    ))
}

/// Restores a backup into the image at `path` (3.x `restore_backup_to_path`
/// with `allow_allocate=True`).
///
/// # Errors
/// [`Error::Restore`] for refusals and failed restores that were undone,
/// [`Error::RestoreNotUndone`] when the undo failed too; format errors of
/// the image as they are.
pub fn restore_to_path(
    backup: &GameBackup,
    path: &Path,
    options: &mut RestoreOptions<'_>,
) -> Result<RestoreReport> {
    if !path.is_file() {
        return Err(restore_error(format!("Target missing: {}", path.display())));
    }
    let result = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(Error::from)
        .and_then(Qcow2::open_writable)
        .and_then(|mut device| restore_to_device(backup, &mut device, path, options));
    result.map_err(|error| match error {
        Error::Safety(message)
        | Error::Qcow2Write(message)
        | Error::Qcow2Unsupported(message)
        | Error::Remap(message)
        | Error::FatxFormat(message)
        | Error::FatxBounds(message) => Error::Restore(message),
        other => other,
    })
}

/// Restores a backup into an open, writable image.
///
/// # Errors
/// See [`restore_to_path`]; here no error is converted.
pub fn restore_to_device<F: HostFile>(
    backup: &GameBackup,
    device: &mut Qcow2<F>,
    target_path: &Path,
    options: &mut RestoreOptions<'_>,
) -> Result<RestoreReport> {
    if backup.fatx_cluster_size == 0 {
        return Err(restore_error("Invalid fatx_cluster_size in backup"));
    }
    let plan = build_plan(backup, device)?;
    check_disk_space(device, backup, &plan, options)?;
    let undo = capture_guest_undo(device, backup, &plan)?;
    let checkpoint = device.capture_host_checkpoint()?;
    let allocated_before = device.clusters_allocated();
    let grown_before = device.host_bytes_grown();

    let outcome = apply_plan(device, backup, &plan)
        .and_then(|written| verify(device, backup, &plan, options).map(|()| written));
    let envelopes_written = match outcome {
        Ok(written) => written,
        Err(error) => {
            let rolled_back = rollback(device, &undo, &checkpoint);
            return Err(if rolled_back {
                restore_error(format!(
                    "Restore failed ({error}). HDD restored to previous state (guest undo + QCOW2 checkpoint)."
                ))
            } else {
                Error::RestoreNotUndone(format!(
                    "Restore failed ({error}). WARNING: incomplete undo — do not start xemu on this HDD; restore from a previous SaveState backup if available."
                ))
            });
        }
    };

    Ok(RestoreReport {
        target_path: target_path.to_path_buf(),
        title_id: backup.title_id.clone(),
        directory_entries: backup.directory_entries.len(),
        fat_bytes: backup
            .fat_runs
            .iter()
            .map(|run| run.blob.len() as u64)
            .sum(),
        data_clusters: backup.data_chunks.len(),
        verified: true,
        clusters_allocated: device.clusters_allocated() - allocated_before,
        host_bytes_grown: device.host_bytes_grown() - grown_before,
        allocate_used: true,
        envelopes_written,
        mode: plan.mode,
        clusters_remapped: plan.clusters_remapped,
        rolled_back: false,
        peer_titles_verified: plan.peer_title_ids.len(),
    })
}

fn build_plan<F: HostFile>(backup: &GameBackup, device: &mut Qcow2<F>) -> Result<Plan> {
    let mut plan = Plan {
        pending: Vec::new(),
        mode: RestoreMode::SameGuest,
        clusters_remapped: 0,
        use_envelopes: true,
        peer_title_ids: BTreeSet::new(),
    };
    let partition = backup.partition_name();
    let fits = region(&partition).is_some_and(|region| region.end() <= device.size());
    if !fits {
        // No Xbox layout to check against: the writes go where the backup says.
        plan.pending = surgical_pending(backup);
        return Ok(plan);
    }

    let volume = Volume::open_partition(device, &partition)?;
    let own_title = backup.title_id.to_lowercase();
    plan.peer_title_ids = volume
        .list_games(device, &["UDATA"])?
        .into_iter()
        .map(|game| game.title_id.to_lowercase())
        .filter(|title| *title != own_title)
        .collect();

    let mut remap = !same_guest_possible(backup, &volume, device)?;
    if !remap && !geometry_matches(backup, &volume) {
        // The backup's offsets do not fit this disk: remap.
        remap = true;
    }
    if remap {
        let remap_plan = build_remap_plan(backup, &volume, device)?;
        plan.clusters_remapped = remap_plan.cluster_map.len();
        plan.pending = remap_plan.pending;
        plan.mode = RestoreMode::Remap;
        plan.use_envelopes = false;
    } else {
        check_same_guest_geometry(backup, &volume)?;
        plan.pending = surgical_pending(backup);
        place_title_entry(backup, &volume, device, &mut plan.pending)?;
    }
    Ok(plan)
}

/// 4.0 fix. 3.x writes the title's own `UDATA` entry at its offset on the
/// source disk. On another disk that offset can be past the end marker of
/// `UDATA` (the title is not listed and the restore is undone), in another
/// directory, or next to the title's own entry (two entries, the old one
/// listed first). Here the entry goes to the title's entry on the target,
/// else to its backup offset when that slot is free and listed, else to the
/// first free slot of `UDATA`. When that is the backup offset, nothing
/// changes: the same bytes as 3.x.
fn place_title_entry<F: HostFile>(
    backup: &GameBackup,
    volume: &Volume,
    device: &mut Qcow2<F>,
    pending: &mut Vec<(u64, Vec<u8>)>,
) -> Result<()> {
    let Some((original, raw)) = own_title_entry(backup) else {
        return Ok(());
    };
    let root = volume.header.root_dir_first_cluster;
    let udata = volume
        .find_child(device, root, "UDATA")?
        .filter(DirectoryEntry::is_directory)
        .ok_or_else(|| restore_error("UDATA missing on target: restore impossible"))?;
    let slot = match volume.find_child(device, udata.first_cluster, &backup.title_id)? {
        Some(existing) => existing.guest_offset,
        None if volume.is_reachable_free_slot(device, udata.first_cluster, *original)? => *original,
        None => volume.find_directory_slot(device, udata.first_cluster)?.0,
    };
    if slot == *original {
        return Ok(());
    }
    let end_marker = end_marker_after(volume, device, slot)?;
    for (offset, payload) in pending.iter_mut() {
        if *offset == *original && payload == raw {
            *offset = slot;
        }
    }
    pending.extend(end_marker);
    Ok(())
}

/// When the title takes the slot that ended the listing, the next slot of
/// the same directory cluster becomes the end marker.
fn end_marker_after<F: HostFile>(
    volume: &Volume,
    device: &mut Qcow2<F>,
    slot: u64,
) -> Result<Option<(u64, Vec<u8>)>> {
    let current = device.read_at(slot, 1)?;
    if !matches!(current.first(), Some(&(DIRENT_NEVER_USED | DIRENT_END))) {
        return Ok(None);
    }
    let next = slot + DIRENT_SIZE;
    if volume.cluster_for_offset(next) != volume.cluster_for_offset(slot) {
        return Ok(None);
    }
    let mut marker = vec![0u8; to_usize(DIRENT_SIZE)];
    marker[0] = DIRENT_END;
    Ok(Some((next, marker)))
}

/// True when the backup's guest offsets are right for the target FATX.
pub fn geometry_matches(backup: &GameBackup, volume: &Volume) -> bool {
    if u64::from(backup.fatx_cluster_size) != volume.header.cluster_size
        || u64::from(backup.fat_entry_size) != volume.header.fat_entry_size
    {
        return false;
    }
    backup
        .data_chunks
        .iter()
        .all(|chunk| volume.cluster_offset(chunk.cluster).ok() == Some(chunk.guest_offset))
        && backup
            .fat_runs
            .iter()
            .all(|run| volume.fat_entry_offset(run.first_cluster).ok() == Some(run.guest_offset))
        && backup
            .directory_entries
            .iter()
            .all(|(offset, _)| volume.partition.contains(*offset))
}

fn check_same_guest_geometry(backup: &GameBackup, volume: &Volume) -> Result<()> {
    if u64::from(backup.fatx_cluster_size) != volume.header.cluster_size {
        return Err(restore_error(format!(
            "Backup fatx_cluster_size ({}) != target ({})",
            backup.fatx_cluster_size, volume.header.cluster_size
        )));
    }
    if u64::from(backup.fat_entry_size) != volume.header.fat_entry_size {
        return Err(restore_error(format!(
            "Backup fat_entry_size ({}) != target ({})",
            backup.fat_entry_size, volume.header.fat_entry_size
        )));
    }
    if !geometry_matches(backup, volume) {
        return Err(restore_error(
            "Target FATX geometry differs from backup (cluster/FAT offsets misaligned). Same-guest restore rejected to avoid corruption; retry with automatic remap.",
        ));
    }
    Ok(())
}

fn surgical_pending(backup: &GameBackup) -> Vec<(u64, Vec<u8>)> {
    let mut pending: Vec<(u64, Vec<u8>)> = backup.directory_entries.clone();
    pending.extend(
        backup
            .fat_runs
            .iter()
            .map(|run| (run.guest_offset, run.blob.clone())),
    );
    pending.extend(
        backup
            .data_chunks
            .iter()
            .map(|chunk| (chunk.guest_offset, chunk.payload.clone())),
    );
    pending
}

/// QCOW2 clusters a list of writes touches.
fn touched_clusters(pending: &[(u64, Vec<u8>)], cluster_size: u64) -> BTreeSet<u64> {
    let mut touched = BTreeSet::new();
    for (offset, payload) in pending {
        if payload.is_empty() {
            continue;
        }
        let start = offset / cluster_size;
        let end = (offset + payload.len() as u64 - 1) / cluster_size;
        touched.extend(start..=end);
    }
    touched
}

/// Splits a write into `(cluster, offset in cluster, start, end)` pieces.
fn pieces(offset: u64, len: u64, cluster_size: u64) -> Vec<(u64, u64, u64, u64)> {
    let mut result = Vec::new();
    let mut cursor = 0;
    while cursor < len {
        let guest_offset = offset + cursor;
        let in_cluster = guest_offset % cluster_size;
        let chunk = (len - cursor).min(cluster_size - in_cluster);
        result.push((
            guest_offset / cluster_size,
            in_cluster,
            cursor,
            cursor + chunk,
        ));
        cursor += chunk;
    }
    result
}

fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn check_disk_space<F: HostFile>(
    device: &mut Qcow2<F>,
    backup: &GameBackup,
    plan: &Plan,
    options: &mut RestoreOptions<'_>,
) -> Result<()> {
    let cluster_size = device.cluster_size();
    let mut clusters = BTreeSet::new();
    if plan.use_envelopes && backup.has_qcow2_envelopes() {
        for envelope in &backup.qcow2_envelopes {
            if device.needs_allocation(envelope.guest_cluster)? {
                clusters.insert(envelope.guest_cluster);
            }
        }
    }
    for guest_cluster in touched_clusters_in_order(&plan.pending, cluster_size) {
        if device.needs_allocation(guest_cluster)? {
            clusters.insert(guest_cluster);
        }
    }
    let estimate = clusters.len() as u64 * cluster_size;
    if estimate == 0 {
        return Ok(());
    }
    let free = (options.available_space)()
        .map_err(|error| restore_error(format!("Unable to read disk space: {error}")))?;
    let needed = estimate + 16 * cluster_size;
    if free < needed {
        return Err(restore_error(format!(
            "Insufficient disk space for restore (need about {needed} free bytes, {free} remaining)."
        )));
    }
    Ok(())
}

/// Like [`touched_clusters`] but in the order 3.x checks them (write by
/// write), which decides which error comes first on a damaged image.
fn touched_clusters_in_order(pending: &[(u64, Vec<u8>)], cluster_size: u64) -> Vec<u64> {
    let mut order = Vec::new();
    for (offset, payload) in pending {
        if payload.is_empty() {
            continue;
        }
        let start = offset / cluster_size;
        let end = (offset + payload.len() as u64 - 1) / cluster_size;
        order.extend(start..=end);
    }
    order
}

/// The guest bytes the restore will overwrite, merged into ranges.
fn capture_guest_undo<F: HostFile>(
    device: &mut Qcow2<F>,
    backup: &GameBackup,
    plan: &Plan,
) -> Result<Vec<(u64, Vec<u8>)>> {
    let cluster_size = device.cluster_size();
    let mut ranges: Vec<(u64, u64)> = plan
        .pending
        .iter()
        .map(|(offset, payload)| (*offset, payload.len() as u64))
        .collect();
    if plan.use_envelopes && backup.has_qcow2_envelopes() {
        for envelope in &backup.qcow2_envelopes {
            if device.needs_allocation(envelope.guest_cluster)? {
                continue;
            }
            ranges.push((
                envelope.guest_cluster * cluster_size,
                envelope.payload.len() as u64,
            ));
        }
    }
    let mut undo = Vec::new();
    for (offset, size) in merge_ranges(&ranges) {
        match device.read_at(offset, size) {
            Ok(data) => undo.push((offset, data)),
            // Unreadable here (compressed, out of range): the QCOW2
            // checkpoint covers it.
            Err(Error::Qcow2Write(_) | Error::Qcow2Unsupported(_) | Error::Value(_)) => {}
            Err(other) => return Err(other),
        }
    }
    Ok(undo)
}

/// Merges overlapping or touching `(offset, size)` ranges.
fn merge_ranges(ranges: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut points: Vec<(u64, u64)> = ranges
        .iter()
        .filter(|(_, size)| *size > 0)
        .map(|&(offset, size)| (offset, offset + size))
        .collect();
    points.sort_unstable();
    let mut merged = Vec::new();
    let Some(&(mut start, mut end)) = points.first() else {
        return merged;
    };
    for &(next_start, next_end) in &points[1..] {
        if next_start <= end {
            end = end.max(next_end);
        } else {
            merged.push((start, end - start));
            start = next_start;
            end = next_end;
        }
    }
    merged.push((start, end - start));
    merged
}

fn apply_plan<F: HostFile>(device: &mut Qcow2<F>, backup: &GameBackup, plan: &Plan) -> Result<u64> {
    if plan.use_envelopes {
        check_allocation_safe(backup, device, &plan.pending)?;
    }
    device.allocating(|device| {
        let mut envelopes_written = 0;
        if plan.use_envelopes && backup.has_qcow2_envelopes() {
            let source = u64::from(backup.qcow2_cluster_size);
            if source != 0 && source != device.cluster_size() {
                return Err(restore_error(format!(
                    "Backup qcow2_cluster_size ({source}) != target ({})",
                    device.cluster_size()
                )));
            }
            for envelope in &backup.qcow2_envelopes {
                if !device.needs_allocation(envelope.guest_cluster)? {
                    continue;
                }
                device.write_guest_cluster(envelope.guest_cluster, &envelope.payload, true)?;
                envelopes_written += 1;
            }
            for (offset, payload) in &plan.pending {
                device.write_at(*offset, payload, true)?;
            }
        } else {
            write_pending_coalesced(device, &plan.pending)?;
        }
        Ok(envelopes_written)
    })
}

/// A backup without envelopes (XBSV 6) must not allocate a cluster it only
/// partly covers: the rest of the cluster (FAT, root directory) would
/// become zeros.
fn check_allocation_safe<F: HostFile>(
    backup: &GameBackup,
    device: &mut Qcow2<F>,
    pending: &[(u64, Vec<u8>)],
) -> Result<()> {
    if backup.has_qcow2_envelopes() {
        return Ok(());
    }
    let cluster_size = device.cluster_size();
    let coverage = coverage_by_cluster(pending, cluster_size);
    let mut dangerous = Vec::new();
    for guest_cluster in touched_clusters(pending, cluster_size) {
        if !device.needs_allocation(guest_cluster)?
            || device.is_compressed_cluster(guest_cluster)?
        {
            continue;
        }
        if coverage.get(&guest_cluster).copied().unwrap_or(0) < cluster_size {
            dangerous.push(guest_cluster);
        }
    }
    if dangerous.is_empty() {
        return Ok(());
    }
    let more = if dangerous.len() > 8 { "..." } else { "" };
    Err(restore_error(format!(
        "Allocate on unallocated/zero QCOW2 clusters with partial coverage (they share FAT/root with the save). XBSV v6 backups without envelopes are unsafe on a virgin/sparse HDD. At-risk clusters: {:?}{more}. Recreate the backup (XBSV v7 with QCOW2 envelopes).",
        &dangerous[..dangerous.len().min(8)]
    )))
}

/// Bytes of each QCOW2 cluster covered by the writes (each byte once).
fn coverage_by_cluster(pending: &[(u64, Vec<u8>)], cluster_size: u64) -> BTreeMap<u64, u64> {
    let mut covered: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
    for (offset, payload) in pending {
        for (cluster, in_cluster, start, end) in pieces(*offset, payload.len() as u64, cluster_size)
        {
            covered
                .entry(cluster)
                .or_default()
                .push((in_cluster, in_cluster + end - start));
        }
    }
    covered
        .into_iter()
        .map(|(cluster, ranges)| {
            let sizes: Vec<(u64, u64)> = ranges.iter().map(|&(a, b)| (a, b - a)).collect();
            let total = merge_ranges(&sizes).iter().map(|(_, size)| size).sum();
            (cluster, total)
        })
        .collect()
}

/// Read-modify-write per QCOW2 cluster: the current content (decompressed
/// or zeros) with the new bytes on top, written as a whole cluster.
fn write_pending_coalesced<F: HostFile>(
    device: &mut Qcow2<F>,
    pending: &[(u64, Vec<u8>)],
) -> Result<()> {
    let cluster_size = device.cluster_size();
    let mut clusters: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    for (offset, payload) in pending {
        for (cluster, in_cluster, start, end) in pieces(*offset, payload.len() as u64, cluster_size)
        {
            let data = match clusters.entry(cluster) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(device.read_cluster_content(cluster)?),
            };
            let from = to_usize(in_cluster);
            splice(
                data,
                from,
                from.saturating_add(to_usize(end - start)),
                &payload[to_usize(start)..to_usize(end)],
            );
        }
    }
    for (cluster, data) in clusters {
        device.write_guest_cluster(cluster, &data, true)?;
    }
    Ok(())
}

fn verify<F: HostFile>(
    device: &mut Qcow2<F>,
    backup: &GameBackup,
    plan: &Plan,
    options: &RestoreOptions<'_>,
) -> Result<()> {
    for (offset, payload) in &plan.pending {
        let actual = device.read_at(*offset, payload.len() as u64)?;
        if actual != *payload {
            return Err(restore_error(format!(
                "Read-back verification failed @ guest 0x{offset:x}"
            )));
        }
    }
    verify_title_visible(device, backup)?;
    if let Some(message) = &options.fail_at_last_check {
        return Err(restore_error(message.clone()));
    }
    verify_peer_titles(device, backup, &plan.peer_title_ids)
}

fn verify_title_visible<F: HostFile>(device: &mut Qcow2<F>, backup: &GameBackup) -> Result<()> {
    let partition = backup.partition_name();
    let Some(region) = region(&partition) else {
        return Ok(());
    };
    if region.end() > device.size() {
        return Ok(());
    }
    let volume = Volume::open_partition(device, &partition).map_err(|error| {
        restore_error(format!(
            "FATX verification failed opening partition {partition}: {error}"
        ))
    })?;
    let title = backup.title_id.to_lowercase();
    let found = volume
        .list_games(device, &["UDATA", "TDATA"])?
        .iter()
        .any(|game| game.title_id.to_lowercase() == title);
    if found {
        Ok(())
    } else {
        Err(restore_error(format!(
            "Title ID {} not visible in FATX after restore (likely shared QCOW2/FAT metadata corruption or failed remap).",
            backup.title_id
        )))
    }
}

fn verify_peer_titles<F: HostFile>(
    device: &mut Qcow2<F>,
    backup: &GameBackup,
    peers: &BTreeSet<String>,
) -> Result<()> {
    if peers.is_empty() {
        return Ok(());
    }
    let partition = backup.partition_name();
    let Some(region) = region(&partition) else {
        return Ok(());
    };
    if region.end() > device.size() {
        return Ok(());
    }
    let volume = Volume::open_partition(device, &partition)?;
    let after: BTreeSet<String> = volume
        .list_games(device, &["UDATA"])?
        .into_iter()
        .map(|game| game.title_id.to_lowercase())
        .collect();
    let missing: Vec<&str> = peers.difference(&after).map(String::as_str).collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(restore_error(format!(
            "After restore, Title IDs that were present before are missing (possible corruption): {}",
            missing.join(", ")
        )))
    }
}

/// Best-effort undo. True when the checkpoint or the old bytes went back.
fn rollback<F: HostFile>(
    device: &mut Qcow2<F>,
    undo: &[(u64, Vec<u8>)],
    checkpoint: &HostCheckpoint,
) -> bool {
    let mut restored = false;
    if device.restore_host_checkpoint(checkpoint).is_err() {
        return restored;
    }
    restored = true;
    for (offset, payload) in undo {
        match device.write_at(*offset, payload, false) {
            Ok(()) => {}
            Err(Error::Qcow2Write(_) | Error::Qcow2Unsupported(_)) => {
                // After the checkpoint the cluster may be unallocated again.
                if device.write_at(*offset, payload, true).is_err() {
                    return restored;
                }
            }
            Err(_) => return restored,
        }
    }
    let _ = device.flush();
    restored
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_when_they_touch_or_overlap() {
        assert_eq!(
            merge_ranges(&[(10, 5), (0, 10), (30, 2), (31, 4), (40, 0)]),
            vec![(0, 15), (30, 5)]
        );
        assert_eq!(merge_ranges(&[]), Vec::new());
    }

    #[test]
    fn coverage_counts_each_byte_once() {
        let pending = vec![(0, vec![1; 10]), (5, vec![2; 10]), (4096, vec![3; 4])];
        let coverage = coverage_by_cluster(&pending, 4096);
        assert_eq!(coverage[&0], 15);
        assert_eq!(coverage[&1], 4);
    }
}
