//! The xemu handler: the saves of one title (`E:\UDATA\<title id>`) inside
//! the xemu hard disk (`xbox_hdd.qcow2`). Only that title is backed up and
//! restored, never the whole disk.
//!
//! - Backup: the title goes into an XBSV file (`xemu_save.bin`) with its
//!   JSON sidecar (`xemu_save.json`), the same two entries a 3.x backup
//!   holds, so 3.x restores 4.0 backups and the reverse. The manifest says
//!   `"handler": "xemu"` and keeps the 3.x fields (`emulator`, `format`,
//!   `title_id`, `hdd_path`, `xbsv_version`, `data_clusters`).
//! - Restore: the title is written back into the disk in place, with the
//!   read-back checks and the undo of `ss-xemu`.
//!
//! A restore needs xemu closed: it keeps the disk open and would write its
//! own copy over the restored save. The caller tells which programs run
//! ([`crate::Programs`]). A backup only reads the disk and is made also
//! with xemu open (3.x refused it).
//!
//! The disk code itself is in `ss-xemu`.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ss_archive::{
    APP_NAME, ArchiveError, ArchiveWriter, BackupRequest, Handler, MANIFEST_PATH, MANIFEST_SCHEMA,
    MAX_MANIFEST_BYTES, Manifest, Observer, RestoreError, RestoreReport, WrittenBackup,
    current_platform, parse_manifest,
};
use ss_model::{Profile, ProfileId, SaveProfile};
use ss_xemu::fatx::{DIRECTORY_ATTRIBUTE, Volume};
use ss_xemu::restore::check_target_writable;
use ss_xemu::xbsv::{self, GameBackup};
use ss_xemu::{Qcow2, RestoreOptions, backup_title};
use zip::ZipArchive;

use crate::backup::{BackupJob, check_limits};
use crate::checks::{check_overlap, missing_paths};
use crate::context::{AppContext, Disk, Programs, SystemDisk};
use crate::error::{ProfileError, RestoreFailure};
use crate::handler::SaveHandler;

/// Top folder of the manifest in every backup; never part of a save.
const MANIFEST_FOLDER: &str = "savestate/";

/// The largest XBSV file a backup may hold. Xbox saves are small; this
/// only stops a damaged or foreign zip from filling the memory.
const MAX_XBSV_BYTES: u64 = 512 * 1024 * 1024;

/// What can go wrong with an xemu disk or an xemu backup.
#[derive(Debug, thiserror::Error)]
pub enum XemuError {
    /// xemu keeps the disk open and would overwrite the restore.
    #[error("xemu is running: close it before restoring")]
    Running,
    /// The backup is of another game.
    #[error("the backup holds title {backup}, the profile is for title {profile}")]
    TitleMismatch { backup: String, profile: String },
    /// The disk cannot be read, backed up or restored (the message of
    /// `ss-xemu` says why; a failed restore says whether the undo worked).
    #[error("{path}: {source}")]
    Disk {
        path: PathBuf,
        #[source]
        source: ss_xemu::Error,
    },
    /// The XBSV file in the backup cannot be read.
    #[error("invalid XBSV backup in {path}: {source}")]
    Backup {
        path: PathBuf,
        #[source]
        source: ss_xemu::Error,
    },
}

/// The names of the xemu program (`xemuw.exe`: the build without console
/// of older versions).
const PROGRAM_NAMES: [&str; 3] = ["xemu", "xemu.exe", "xemuw.exe"];

/// The disk of an xemu profile, for the restore window.
#[derive(Debug)]
pub struct XemuDisk {
    pub path: PathBuf,
    /// Why nothing can be restored into it now.
    pub problem: Option<ProfileError>,
}

/// The xemu disk of the profile `id` and whether a restore could use it
/// now. `None`: not an xemu profile. Writes nothing.
pub fn xemu_disk(ctx: &AppContext, id: ProfileId) -> Option<XemuDisk> {
    let saves = ctx.profiles.get(id)?.as_saves()?;
    let Ok(SaveHandler::XemuTitle { hdd, .. }) = SaveHandler::for_profile(saves) else {
        return None;
    };
    Some(XemuDisk {
        problem: check_disk(ctx, &hdd).err(),
        path: hdd,
    })
}

fn refuse_if_running(programs: &dyn Programs) -> Result<(), XemuError> {
    if programs.any_running(&PROGRAM_NAMES) {
        Err(XemuError::Running)
    } else {
        Ok(())
    }
}

/// The disk is there, xemu is closed, the file can be written and holds
/// the partition with the saves.
fn check_disk(ctx: &AppContext, hdd: &Path) -> Result<(), ProfileError> {
    let missing = missing_paths(&[hdd.to_path_buf()]);
    if !missing.is_empty() {
        return Err(ProfileError::PathsMissing(missing));
    }
    refuse_if_running(ctx.programs.as_ref()).map_err(ProfileError::Xemu)?;
    check_target_writable(hdd)
        .and_then(|()| {
            // Opened for writing as the restore will do, but not written.
            let file = File::options().read(true).write(true).open(hdd)?;
            let mut device = Qcow2::open_writable(file)?;
            Volume::open_partition(&mut device, "E").map(drop)
        })
        .map_err(|source| ProfileError::Xemu(disk_error(hdd, source)))
}

fn disk_error(path: &Path, source: ss_xemu::Error) -> XemuError {
    XemuError::Disk {
        path: path.to_path_buf(),
        source,
    }
}

/// Files of the title and their size, from the directory entries of the
/// backup (the title folder itself and sub-folders left out).
fn files_and_bytes(backup: &GameBackup) -> (usize, u64) {
    let files: Vec<u64> = backup
        .directory_entries
        .iter()
        .filter(|(_, raw)| raw.len() == 64 && raw[1] & DIRECTORY_ATTRIBUTE == 0)
        .map(|(_, raw)| u64::from(u32::from_le_bytes([raw[48], raw[49], raw[50], raw[51]])))
        .collect();
    (files.len(), files.iter().sum())
}

/// The title as XBSV bytes and sidecar text. `with_hash`: the SHA-256 of
/// the whole disk goes into the backup, as 3.x does. It reads the whole
/// file, so the plan puts zeros of the same length in its place: the size
/// it measures is the size written.
fn read_title(
    hdd: &Path,
    title_id: &str,
    created_at: jiff::Timestamp,
    with_hash: bool,
) -> Result<(GameBackup, Vec<u8>, String), ss_xemu::Error> {
    let mut device = Qcow2::open(File::open(hdd)?)?;
    let backup = backup_title(&mut device, title_id, hdd, created_at, || {
        if with_hash {
            Ok(ss_xemu::backup::sha256_file(hdd)?)
        } else {
            Ok("0".repeat(64))
        }
    })?;
    let bin = xbsv::serialize(&backup)?;
    let sidecar = xbsv::sidecar_text(&xbsv::sidecar(&backup, &bin, xbsv::BIN_NAME));
    Ok((backup, bin, sidecar))
}

// ---------------------------------------------------------------- backup

/// Checks a backup of `title_id` on `hdd`, in the same order as the other
/// handlers: disk present, backup folder, the title on the disk, size
/// limit, free space.
pub(crate) fn plan_backup_job(
    ctx: &AppContext,
    backup_folder: &Path,
    profile: &Profile,
    saves: &SaveProfile,
    hdd: &Path,
    title_id: &str,
) -> Result<BackupJob, ProfileError> {
    let disks = [hdd.to_path_buf()];
    let missing = missing_paths(&disks);
    if !missing.is_empty() {
        return Err(ProfileError::PathsMissing(missing));
    }
    check_overlap(&disks, backup_folder)?;
    let now = ctx.clock.now().timestamp();
    let (backup, bin, sidecar) = read_title(hdd, title_id, now, false)
        .map_err(|source| ProfileError::Xemu(disk_error(hdd, source)))?;
    // What goes into the zip (3.x skipped the size limit: it measured the
    // whole disk).
    let bytes = (bin.len() + sidecar.len()) as u64;
    let (settings, profile_dir) = check_limits(ctx, profile, saves, bytes)?;
    Ok(BackupJob {
        profile_id: profile.id,
        profile_name: profile.name.clone(),
        folder: saves.backup_folder.clone(),
        profile_dir,
        handler: SaveHandler::XemuTitle {
            hdd: hdd.to_path_buf(),
            title_id: title_id.to_owned(),
        },
        settings,
        files: files_and_bytes(&backup).0,
        bytes,
        missing: Vec::new(),
        unreadable: Vec::new(),
    })
}

/// Writes the backup: the disk is read again (xemu may have saved since
/// the plan), the title zipped as XBSV + sidecar, then verified.
pub(crate) fn write_backup(
    request: &BackupRequest<'_>,
    hdd: &Path,
    title_id: &str,
    observer: &mut dyn Observer,
) -> Result<WrittenBackup, ArchiveError> {
    let io_error = |error: io::Error| ArchiveError::Io {
        path: hdd.to_path_buf(),
        source: error,
    };
    if !hdd.is_file() {
        return Err(ArchiveError::SourceMissing(hdd.to_path_buf()));
    }
    let (backup, bin, sidecar) =
        read_title(hdd, title_id, request.now.timestamp(), true).map_err(|error| match error {
            ss_xemu::Error::Io(source) => io_error(source),
            other => io_error(io::Error::new(io::ErrorKind::InvalidData, other)),
        })?;
    if observer.is_cancelled() {
        return Err(ArchiveError::Cancelled);
    }

    let total = (bin.len() + sidecar.len()) as u64;
    let mut writer = ArchiveWriter::create(
        request.profile_dir,
        request.folder,
        request.now,
        request.compression,
    )?;
    writer.add_bytes(xbsv::BIN_NAME, &bin)?;
    writer.add_bytes(xbsv::SIDECAR_NAME, sidecar.as_bytes())?;
    observer.progress(total, total);

    let hdd_text = hdd.to_string_lossy().into_owned();
    let mut extra = serde_json::Map::new();
    extra.insert("emulator".into(), "xemu".into());
    extra.insert("format".into(), "XBSV".into());
    extra.insert("title_id".into(), backup.title_id.clone().into());
    extra.insert("hdd_path".into(), hdd_text.clone().into());
    extra.insert("xbsv_version".into(), backup.format_version.into());
    extra.insert("data_clusters".into(), backup.cluster_count().into());
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA,
        app: Some(APP_NAME.to_owned()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        created_at: Some(request.now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        profile_name: Some(request.profile_name.to_owned()),
        paths: vec![hdd_text],
        multiple_paths: Some(true),
        platform: Some(current_platform().to_owned()),
        handler: Some(Handler::Xemu.as_str().to_owned()),
        // The disk is not stored: `sources` maps paths to archive entries.
        sources: Vec::new(),
        files: writer.entries().to_vec(),
        files_skipped: Vec::new(),
        extra,
    };
    let path = writer.finish(&manifest)?;
    Ok(WrittenBackup {
        path,
        manifest,
        bytes: total,
        skipped: Vec::new(),
        vanished: Vec::new(),
        links_not_followed: Vec::new(),
    })
}

// --------------------------------------------------------------- restore

/// A checked restore of one title into the xemu disk.
#[derive(Debug)]
pub struct XemuRestore {
    archive_path: PathBuf,
    hdd: PathBuf,
    backup: GameBackup,
    files: usize,
    bytes: u64,
    archive_profile: Option<String>,
    /// To look again for a running xemu just before writing.
    programs: Arc<dyn Programs>,
}

impl XemuRestore {
    pub fn archive_path(&self) -> &Path {
        &self.archive_path
    }

    pub fn hdd(&self) -> &Path {
        &self.hdd
    }

    pub fn title_id(&self) -> &str {
        &self.backup.title_id
    }

    /// Files of the title in the backup.
    pub fn files(&self) -> usize {
        self.files
    }

    /// Size of those files.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The profile that made the backup, from its manifest.
    pub fn archive_profile(&self) -> Option<&str> {
        self.archive_profile.as_deref()
    }
}

/// Checks a restore of `archive` into the title `title_id` of `hdd`: the
/// backup readable and of the same title, the disk present and usable,
/// xemu closed. Writes nothing.
pub(crate) fn plan_restore(
    ctx: &AppContext,
    hdd: &Path,
    title_id: &str,
    archive: &Path,
) -> Result<XemuRestore, ProfileError> {
    let ArchiveContents {
        manifest,
        bin,
        sidecar,
    } = read_archive(archive, hdd).map_err(ProfileError::Restore)?;
    if let Some(handler) = manifest
        .as_ref()
        .and_then(|manifest| manifest.handler.as_deref())
        && handler != Handler::Xemu.as_str()
    {
        return Err(ProfileError::Restore(RestoreError::UnsupportedHandler(
            handler.to_owned(),
        )));
    }
    let backup =
        xbsv::load(&bin, sidecar.as_deref(), Some(archive.to_path_buf())).map_err(|source| {
            ProfileError::Xemu(XemuError::Backup {
                path: archive.to_path_buf(),
                source,
            })
        })?;
    let backup_title = backup.title_id.trim().to_lowercase();
    if !backup_title.is_empty() && backup_title != title_id {
        return Err(ProfileError::Xemu(XemuError::TitleMismatch {
            backup: backup_title,
            profile: title_id.to_owned(),
        }));
    }

    check_disk(ctx, hdd)?;
    let (files, bytes) = files_and_bytes(&backup);
    Ok(XemuRestore {
        archive_path: archive.to_path_buf(),
        hdd: hdd.to_path_buf(),
        backup,
        files,
        bytes,
        archive_profile: manifest.and_then(|manifest| manifest.profile_name),
        programs: Arc::clone(&ctx.programs),
    })
}

/// Writes the title into the disk. Any failure after the first write is
/// undone by `ss-xemu` (its message says whether the undo worked).
pub(crate) fn run_restore(
    job: XemuRestore,
    observer: &mut dyn Observer,
) -> Result<RestoreReport, RestoreFailure> {
    if observer.is_cancelled() {
        return Err(RestoreFailure::Archive(RestoreError::Cancelled));
    }
    // Again: other restores of the same job may have taken a while.
    refuse_if_running(job.programs.as_ref()).map_err(RestoreFailure::Xemu)?;
    let failure = |source| RestoreFailure::Xemu(disk_error(&job.hdd, source));
    check_target_writable(&job.hdd).map_err(failure)?;
    let folder = job.hdd.parent().unwrap_or(&job.hdd).to_path_buf();
    let mut space = || SystemDisk.available_space(&folder);
    let mut options = RestoreOptions {
        available_space: &mut space,
        fail_at_last_check: None,
    };
    ss_xemu::restore_to_path(&job.backup, &job.hdd, &mut options).map_err(failure)?;
    observer.progress(job.bytes, job.bytes);
    Ok(RestoreReport {
        restored: vec![job.hdd],
        untouched: Vec::new(),
        files: job.files,
        bytes: job.bytes,
        leftovers: Vec::new(),
    })
}

/// What a restore needs from a backup.
struct ArchiveContents {
    manifest: Option<Manifest>,
    /// The XBSV file.
    bin: Vec<u8>,
    sidecar: Option<Vec<u8>>,
}

/// The manifest, the XBSV bytes and the sidecar of a backup. The entries
/// are found as 3.x does: `xemu_save.bin` / `xemu_save.json` in any
/// folder, else the first `.bin` / `.json`; the manifest folder and
/// folders are skipped.
#[allow(clippy::case_sensitive_file_extension_comparisons)] // Lowercased first, as 3.x.
fn read_archive(archive: &Path, hdd: &Path) -> Result<ArchiveContents, RestoreError> {
    let file = File::open(archive).map_err(|source| RestoreError::Open {
        path: archive.to_path_buf(),
        source,
    })?;
    let mut zip = ZipArchive::new(file).map_err(|source| RestoreError::NotAZip {
        path: archive.to_path_buf(),
        source,
    })?;
    let mut names = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|error| RestoreError::Damaged {
            entry: format!("#{index}"),
            detail: error.to_string(),
        })?;
        let name = entry
            .name()
            .map_err(|error| RestoreError::Damaged {
                entry: format!("#{index}"),
                detail: error.to_string(),
            })?
            .into_owned();
        if !entry.is_dir() {
            names.push(name);
        }
    }

    let manifest = if names.iter().any(|name| name == MANIFEST_PATH) {
        let data = read_entry(&mut zip, MANIFEST_PATH, MAX_MANIFEST_BYTES)?;
        // As the other restores: a manifest that cannot be read is ignored.
        std::str::from_utf8(&data)
            .ok()
            .and_then(|text| parse_manifest(text).ok())
    } else {
        None
    };

    let (mut bin, mut json, mut fallback_bin, mut fallback_json) = (None, None, None, None);
    for name in &names {
        if name.ends_with('/') || name.starts_with(MANIFEST_FOLDER) {
            continue;
        }
        let base = name.rsplit('/').next().unwrap_or(name).to_lowercase();
        if base == xbsv::BIN_NAME {
            bin = Some(name.clone());
        } else if base == xbsv::SIDECAR_NAME {
            json = Some(name.clone());
        } else if fallback_bin.is_none() && base.ends_with(".bin") {
            fallback_bin = Some(name.clone());
        } else if fallback_json.is_none() && base.ends_with(".json") {
            fallback_json = Some(name.clone());
        }
    }
    let Some(bin_name) = bin.or(fallback_bin) else {
        return Err(RestoreError::NothingFor(hdd.to_path_buf()));
    };
    let bin = read_entry(&mut zip, &bin_name, MAX_XBSV_BYTES)?;
    let json = match json.or(fallback_json) {
        Some(name) => Some(read_entry(&mut zip, &name, MAX_MANIFEST_BYTES)?),
        None => None,
    };
    // A 4.0 manifest has the SHA-256 of every file it holds.
    if let Some(manifest) = &manifest
        && let Some(expected) = manifest.files.iter().find(|file| file.path == bin_name)
        && !expected
            .sha256
            .eq_ignore_ascii_case(&xbsv::sha256_hex(&bin))
    {
        return Err(RestoreError::Damaged {
            entry: bin_name,
            detail: "the checksum does not match the manifest".to_owned(),
        });
    }
    Ok(ArchiveContents {
        manifest,
        bin,
        sidecar: json,
    })
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>, RestoreError> {
    let damaged = |detail: String| RestoreError::Damaged {
        entry: name.to_owned(),
        detail,
    };
    let entry = zip
        .by_name(name)
        .map_err(|error| damaged(error.to_string()))?;
    let mut data = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|error| damaged(error.to_string()))?;
    if data.len() as u64 > limit {
        return Err(damaged("too large for an xemu save".to_owned()));
    }
    Ok(data)
}
