//! Restore of a backup zip that belongs to no profile ("Load from ZIP"
//! with no profile selected, 3.x `_handle_standalone_zip_restore`): the
//! destinations are the paths written in the zip's own manifest.
//!
//! 3.x restored such a zip with the generic code whatever made it, and to
//! the manifest paths as they were. 4.0 checks first, and nothing is
//! written when a check fails:
//! - the zip must have a manifest with paths (3.x asked for
//!   `profile_name` and `created_at`, then failed later without paths);
//! - it must come from this kind of system: a Linux path on Windows is not
//!   a full path, and 3.x would have written it below the current folder;
//! - only plain files and folders: an emulator backup (PCSX2 card, xemu
//!   disk, Ymir backup RAM) needs its profile to know where it goes;
//! - the usual restore checks (`ss_archive::plan_restore`) and no
//!   destination inside the backup folder or around it.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use ss_archive::{
    Handler, MANIFEST_PATH, MAX_MANIFEST_BYTES, Manifest, RestoreError, current_platform,
    parse_manifest, plan_restore,
};
use zip::ZipArchive;

use crate::checks::{backup_folder, check_overlap};
use crate::context::AppContext;
use crate::error::{LooseArchiveError, ProfileError};
use crate::restore::{ProfileRestore, RestoreJob};

/// The manifest of a backup zip (`savestate/manifest.json`).
///
/// # Errors
/// The file cannot be opened, is not a zip, has no manifest or a manifest
/// that is not a JSON object (or larger than [`MAX_MANIFEST_BYTES`]).
pub fn read_archive_manifest(archive: &Path) -> Result<Manifest, ProfileError> {
    let file = File::open(archive).map_err(|source| {
        ProfileError::Restore(RestoreError::Open {
            path: archive.to_path_buf(),
            source,
        })
    })?;
    let mut zip = ZipArchive::new(file).map_err(|source| {
        ProfileError::Restore(RestoreError::NotAZip {
            path: archive.to_path_buf(),
            source,
        })
    })?;
    let entry = zip
        .by_name(MANIFEST_PATH)
        .map_err(|_| ProfileError::LooseArchive(LooseArchiveError::NoManifest))?;
    if entry.size() > MAX_MANIFEST_BYTES {
        return Err(ProfileError::LooseArchive(LooseArchiveError::BadManifest(
            "too large".to_owned(),
        )));
    }
    let mut text = String::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|error| {
            ProfileError::LooseArchive(LooseArchiveError::BadManifest(error.to_string()))
        })?;
    parse_manifest(&text).map_err(|error| {
        ProfileError::LooseArchive(LooseArchiveError::BadManifest(error.to_string()))
    })
}

/// Checks the restore of a zip to the paths its manifest names. Writes
/// nothing. The result has no profile id; its name is the manifest's
/// `profile_name` (the file name when there is none).
///
/// # Errors
/// See [`LooseArchiveError`]; [`ProfileError::Restore`] holds the archive
/// checks.
pub fn plan_loose_restore(
    ctx: &AppContext,
    archive: &Path,
) -> Result<ProfileRestore, ProfileError> {
    let manifest = read_archive_manifest(archive)?;
    let loose = |error| ProfileError::LooseArchive(error);
    if let Some(handler) = manifest.handler.as_deref()
        && handler != Handler::Generic.as_str()
    {
        return Err(loose(LooseArchiveError::EmulatorBackup(handler.to_owned())));
    }
    if let Some(platform) = manifest.platform.as_deref()
        && !platform.eq_ignore_ascii_case(current_platform())
    {
        return Err(loose(LooseArchiveError::OtherSystem(platform.to_owned())));
    }
    if manifest.paths.is_empty() {
        return Err(loose(LooseArchiveError::NoPaths));
    }
    let destinations: Vec<PathBuf> = manifest.paths.iter().map(PathBuf::from).collect();
    // A manifest without `platform` (hand-made, or very old): a path that
    // is not full on this system is refused here, before any other check.
    if let Some(relative) = destinations.iter().find(|path| !path.is_absolute()) {
        return Err(loose(LooseArchiveError::OtherSystem(format!(
            "{} is not a full path here",
            relative.display()
        ))));
    }
    let backup_folder = backup_folder(ctx).map_err(ProfileError::BackupFolder)?;
    check_overlap(&destinations, &backup_folder)?;
    let plan = plan_restore(archive, &destinations).map_err(ProfileError::Restore)?;
    let profile_name = manifest
        .profile_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            archive
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        });
    Ok(ProfileRestore {
        profile_id: None,
        profile_name,
        plan: RestoreJob::Files(plan),
        warnings: Vec::new(),
    })
}
