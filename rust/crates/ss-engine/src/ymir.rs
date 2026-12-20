//! The Ymir handler: one save inside a Saturn backup RAM file
//! (`bup-int.bin`, or a cartridge `bup-ext-*.bin`).
//!
//! - Backup: the save goes into the zip as `<save id>.bup` (the "Vmem"
//!   format Ymir exports), at the top of the zip, the same layout as a
//!   3.x Ymir backup: 3.x restores 4.0 backups and the other way round.
//!   The manifest says `"handler": "ymir"` and also has the 3.x fields
//!   (`emulator`, `saturn_save_id`, `backup_ram_path`).
//! - Restore: the save is written into the backup RAM in memory, read back
//!   and checked (`ss-saturn-bup`), then the new file replaces the old one
//!   in one step (a failure leaves the old file whole).
//!
//! The backup must hold the profile's save: 3.x imported whatever `.bup`
//! it found first. A backup that is a whole backup RAM image (a 3.x
//! profile backed up as plain files) gives just the save.
//!
//! Ymir should be closed during a restore: it keeps the file mapped in
//! memory and writes it while a game runs. 3.x does not check it either;
//! on Windows the final replace then fails and the old file stays.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ss_archive::{
    APP_NAME, ArchiveError, ArchiveWriter, BackupRequest, Handler, MANIFEST_SCHEMA, Manifest,
    Observer, RestoreError, RestoreReport, WrittenBackup, current_platform,
};
use ss_model::{Profile, SaveProfile};
use ss_saturn_bup::{BackupRam, BupError, SaveFile, VMEM_MAGIC, YMBP_MAGIC};
use ss_store::{Retry, write_atomic};

use crate::backup::{BackupJob, check_limits};
use crate::checks::{check_overlap, missing_paths};
use crate::context::AppContext;
use crate::error::{ProfileError, RestoreFailure};
use crate::handler::SaveHandler;
use crate::pcsx2::read_archive;

/// Top folder of the manifest in every backup; never part of a save.
const MANIFEST_FOLDER: &str = "savestate/";

/// What can go wrong with a Saturn backup RAM or a Ymir backup.
#[derive(Debug, thiserror::Error)]
pub enum YmirError {
    /// The backup holds another save than the profile's.
    #[error("the backup holds the save {backup:?}, the profile is for {profile:?}")]
    SaveMismatch { backup: String, profile: String },
    /// The backup RAM cannot be read, has no such save, is damaged, or
    /// has no room for the save.
    #[error("cannot use the Saturn backup RAM {path}: {source}")]
    BackupRam {
        path: PathBuf,
        #[source]
        source: BupError,
    },
    /// The `.bup` file (or the backup RAM image) in the backup cannot be read.
    #[error("invalid Saturn save in the backup ({entry}): {source}")]
    Backup {
        entry: String,
        #[source]
        source: BupError,
    },
}

// ---------------------------------------------------------------- backup

/// Checks a backup of the save `save_id` of `backup_ram`, in the same
/// order as the Generic handler: file present, backup folder, the save in
/// the file, size limit, free space.
pub(crate) fn plan_backup_job(
    ctx: &AppContext,
    backup_folder: &Path,
    profile: &Profile,
    saves: &SaveProfile,
    backup_ram: &Path,
    save_id: &str,
) -> Result<BackupJob, ProfileError> {
    let files = [backup_ram.to_path_buf()];
    let missing = missing_paths(&files);
    if !missing.is_empty() {
        return Err(ProfileError::PathsMissing(missing));
    }
    check_overlap(&files, backup_folder)?;
    let bup = export(backup_ram, save_id).map_err(|problem| match problem {
        Problem::Io(source) if source.kind() == io::ErrorKind::NotFound => {
            ProfileError::PathsMissing(vec![backup_ram.to_path_buf()])
        }
        Problem::Io(source) => ProfileError::Path {
            path: backup_ram.to_path_buf(),
            source,
        },
        Problem::Bup(source) => ProfileError::Ymir(YmirError::BackupRam {
            path: backup_ram.to_path_buf(),
            source,
        }),
    })?;
    let bytes = bup.len() as u64;
    let (settings, profile_dir) = check_limits(ctx, profile, saves, bytes)?;
    Ok(BackupJob {
        profile_id: profile.id,
        profile_name: profile.name.clone(),
        folder: saves.backup_folder.clone(),
        profile_dir,
        handler: SaveHandler::YmirBup {
            backup_ram: backup_ram.to_path_buf(),
            save_id: save_id.to_owned(),
        },
        settings,
        files: 1,
        bytes,
        missing: Vec::new(),
        unreadable: Vec::new(),
    })
}

/// Writes the backup: the file is read again (it may have changed since
/// the plan), the save exported and zipped, then verified.
pub(crate) fn write_backup(
    request: &BackupRequest<'_>,
    backup_ram: &Path,
    save_id: &str,
    observer: &mut dyn Observer,
) -> Result<WrittenBackup, ArchiveError> {
    let bup = export(backup_ram, save_id).map_err(|error| match error {
        Problem::Io(source) if source.kind() == io::ErrorKind::NotFound => {
            ArchiveError::SourceMissing(backup_ram.to_path_buf())
        }
        Problem::Io(source) => ArchiveError::Io {
            path: backup_ram.to_path_buf(),
            source,
        },
        Problem::Bup(error) => ArchiveError::Io {
            path: backup_ram.to_path_buf(),
            source: io::Error::new(io::ErrorKind::InvalidData, error),
        },
    })?;
    if observer.is_cancelled() {
        return Err(ArchiveError::Cancelled);
    }
    let mut writer = ArchiveWriter::create(
        request.profile_dir,
        request.folder,
        request.now,
        request.compression,
    )?;
    writer.add_bytes(&entry_name(save_id), &bup)?;
    let total = bup.len() as u64;
    observer.progress(total, total);

    let path_text = backup_ram.to_string_lossy().into_owned();
    // The 3.x manifest fields, so 3.x tools read the backup as their own.
    let mut extra = serde_json::Map::new();
    extra.insert("emulator".to_owned(), "Ymir".into());
    extra.insert("saturn_save_id".to_owned(), save_id.into());
    extra.insert("backup_ram_path".to_owned(), path_text.clone().into());
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA,
        app: Some(APP_NAME.to_owned()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        created_at: Some(request.now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        profile_name: Some(request.profile_name.to_owned()),
        paths: vec![path_text],
        multiple_paths: Some(true),
        platform: Some(current_platform().to_owned()),
        handler: Some(Handler::Ymir.as_str().to_owned()),
        // The backup RAM is not stored: `sources` maps paths to entries.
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

/// `<save id>.bup`, as 3.x names it; a character a file name cannot hold
/// becomes `_` (3.x would fail to write it; Saturn names never have one).
fn entry_name(save_id: &str) -> String {
    let safe: String = save_id
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!("{safe}.bup")
}

// --------------------------------------------------------------- restore

/// A checked restore of one save into a backup RAM.
#[derive(Debug)]
pub struct YmirRestore {
    archive_path: PathBuf,
    backup_ram: PathBuf,
    save: SaveFile,
    archive_profile: Option<String>,
    from_whole_image: bool,
}

impl YmirRestore {
    pub fn archive_path(&self) -> &Path {
        &self.archive_path
    }

    pub fn backup_ram(&self) -> &Path {
        &self.backup_ram
    }

    /// The save name, as the profile stores it.
    pub fn save_id(&self) -> String {
        self.save.header.name()
    }

    pub fn files(&self) -> usize {
        1
    }

    /// Size of the save data.
    pub fn bytes(&self) -> u64 {
        self.save.data.len() as u64
    }

    /// The profile that made the backup, from its manifest.
    pub fn archive_profile(&self) -> Option<&str> {
        self.archive_profile.as_deref()
    }

    /// The backup is a whole backup RAM image; only the save is restored.
    pub fn from_whole_image(&self) -> bool {
        self.from_whole_image
    }
}

/// Checks a restore of `archive` into the save `save_id` of `backup_ram`:
/// reads the backup, finds the save in it, and tries the restore on a copy
/// of the backup RAM in memory (room, damaged saves). Writes nothing.
pub(crate) fn plan_restore(
    backup_ram: &Path,
    save_id: &str,
    archive: &Path,
) -> Result<YmirRestore, ProfileError> {
    let contents = read_archive(archive).map_err(ProfileError::Restore)?;
    let manifest = contents.manifest.as_ref();
    if let Some(handler) = manifest.and_then(|manifest| manifest.handler.as_deref())
        && handler != Handler::Ymir.as_str()
        && handler != Handler::Generic.as_str()
    {
        return Err(ProfileError::Restore(RestoreError::UnsupportedHandler(
            handler.to_owned(),
        )));
    }
    let archive_profile = manifest.and_then(|manifest| manifest.profile_name.clone());
    let (save, from_whole_image) = save_in_archive(contents.entries, save_id, backup_ram)?;

    let image = fs::read(backup_ram).map_err(|source| match source.kind() {
        io::ErrorKind::NotFound => ProfileError::PathsMissing(vec![backup_ram.to_path_buf()]),
        _ => ProfileError::Path {
            path: backup_ram.to_path_buf(),
            source,
        },
    })?;
    let ram_problem = |source| {
        ProfileError::Ymir(YmirError::BackupRam {
            path: backup_ram.to_path_buf(),
            source,
        })
    };
    let mut trial = BackupRam::open(image).map_err(ram_problem)?;
    trial.import(&save, true).map_err(ram_problem)?;

    Ok(YmirRestore {
        archive_path: archive.to_path_buf(),
        backup_ram: backup_ram.to_path_buf(),
        save,
        archive_profile,
        from_whole_image,
    })
}

/// Writes the save into the backup RAM. The file is read again: Ymir may
/// have written it since the plan.
pub(crate) fn run_restore(
    job: YmirRestore,
    observer: &mut dyn Observer,
) -> Result<RestoreReport, RestoreFailure> {
    if observer.is_cancelled() {
        return Err(RestoreFailure::Archive(RestoreError::Cancelled));
    }
    let bytes = job.bytes();
    let io_failure = |source| RestoreFailure::Io {
        path: job.backup_ram.clone(),
        source,
    };
    let ram_failure = |source| {
        RestoreFailure::Ymir(YmirError::BackupRam {
            path: job.backup_ram.clone(),
            source,
        })
    };
    let image = fs::read(&job.backup_ram).map_err(io_failure)?;
    let mut ram = BackupRam::open(image).map_err(ram_failure)?;
    ram.import(&job.save, true).map_err(ram_failure)?;
    write_atomic(&job.backup_ram, &ram.into_image(), Retry::DEFAULT).map_err(io_failure)?;
    observer.progress(bytes, bytes);
    Ok(RestoreReport {
        restored: vec![job.backup_ram],
        untouched: Vec::new(),
        files: 1,
        bytes,
        leftovers: Vec::new(),
    })
}

// --------------------------------------------------------------- helpers

enum Problem {
    Io(io::Error),
    Bup(BupError),
}

fn export(backup_ram: &Path, save_id: &str) -> Result<Vec<u8>, Problem> {
    let image = fs::read(backup_ram).map_err(Problem::Io)?;
    BackupRam::open(image)
        .and_then(|ram| ram.export_vmem(save_id))
        .map_err(Problem::Bup)
}

/// Finds the save in a backup:
/// 1. the `.bup` / `.ymbup` files outside `savestate/` (3.x and 4.0
///    backups hold one): the one of the profile's save, else an error
///    naming the save the backup holds;
/// 2. else a single file that is a whole backup RAM image (a profile
///    backed up as plain files): the save is taken out of it.
///
/// Returns the save and whether it came from a whole image.
fn save_in_archive(
    entries: Vec<(String, Vec<u8>)>,
    save_id: &str,
    backup_ram: &Path,
) -> Result<(SaveFile, bool), ProfileError> {
    let entries: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .filter(|(name, _)| !name.starts_with(MANIFEST_FOLDER))
        .collect();
    let backup_problem = |entry: &str, source| {
        ProfileError::Ymir(YmirError::Backup {
            entry: entry.to_owned(),
            source,
        })
    };

    let mut other = None;
    for (name, data) in &entries {
        let extension = Path::new(name).extension().unwrap_or_default();
        let is_save_file = (extension.eq_ignore_ascii_case("bup")
            || extension.eq_ignore_ascii_case("ymbup"))
            && (data.starts_with(&VMEM_MAGIC) || data.starts_with(&YMBP_MAGIC));
        if !is_save_file {
            continue;
        }
        let save = SaveFile::parse(data).map_err(|source| backup_problem(name, source))?;
        if save.header.name() == save_id {
            return Ok((save, false));
        }
        other.get_or_insert(save.header.name());
    }
    if let Some(backup) = other {
        return Err(ProfileError::Ymir(YmirError::SaveMismatch {
            backup,
            profile: save_id.to_owned(),
        }));
    }

    if let [(name, image)] = entries.as_slice()
        && let Ok(whole) = BackupRam::open(image.clone())
    {
        let save = whole
            .export(save_id)
            .map_err(|source| backup_problem(name, source))?;
        return Ok((save, true));
    }
    Err(ProfileError::Restore(RestoreError::NothingFor(
        backup_ram.to_path_buf(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_names_are_safe() {
        assert_eq!(entry_name("SEGARALLY_0"), "SEGARALLY_0.bup");
        assert_eq!(entry_name("A/B:C"), "A_B_C.bup");
    }
}
