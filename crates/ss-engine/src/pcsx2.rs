//! The PCSX2 memory card handler: one save folder inside a `.ps2` card.
//!
//! - Backup: the folder's files go into the zip as `<save_dir>/...`, the
//!   same layout as a 3.x selective backup (3.x restores 4.0 backups too).
//!   The manifest says `"handler": "pcsx2"` and names the folder.
//! - Restore: the folder is replaced inside the card, and the new card
//!   is written in one step (a failure leaves the old card whole).
//!
//! Every trigger goes through here (`plan_job` and `run_job` dispatch on
//! the handler). In 3.x only the single "Backup" button saved one folder;
//! Backup All, groups, shortcuts and auto-backup saved the whole card,
//! and the group restore skipped these profiles.
//!
//! The card code itself is in `ss-ps2mc`.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use ss_archive::{
    APP_NAME, ArchiveError, ArchiveWriter, BackupRequest, Handler, MANIFEST_PATH, MANIFEST_SCHEMA,
    MAX_MANIFEST_BYTES, Manifest, Observer, RestoreError, RestoreReport, WrittenBackup,
    current_platform, parse_manifest,
};
use ss_model::{Profile, SaveProfile};
use ss_ps2mc::{CardError, MemoryCard, SaveFile, Tod};
use ss_store::{Retry, write_atomic};
use zip::ZipArchive;

use crate::backup::{BackupJob, check_limits};
use crate::checks::{check_overlap, missing_paths};
use crate::context::AppContext;
use crate::error::{ProfileError, RestoreFailure};
use crate::handler::SaveHandler;

/// Manifest field with the name of the save folder on the card.
const MANIFEST_SAVE_DIR: &str = "save_dir";

/// Top folder of the manifest in every backup; never part of a save.
const MANIFEST_FOLDER: &str = "savestate";

/// The most a backup may hold once unpacked: the largest card the card
/// code accepts (256 MiB) and some room. A larger zip is not one of ours.
const MAX_ARCHIVE_BYTES: u64 = 300 * 1024 * 1024;

// ---------------------------------------------------------------- backup

/// Checks a backup of the save folder `save_dir` of `card`, in the same
/// order as the Generic handler: card present, backup folder, the folder
/// on the card, size limit, free space.
pub(crate) fn plan_backup_job(
    ctx: &AppContext,
    backup_folder: &Path,
    profile: &Profile,
    saves: &SaveProfile,
    card: &Path,
    save_dir: &str,
) -> Result<BackupJob, ProfileError> {
    let cards = [card.to_path_buf()];
    let missing = missing_paths(&cards);
    if !missing.is_empty() {
        return Err(ProfileError::PathsMissing(missing));
    }
    check_overlap(&cards, backup_folder)?;
    let files = read_card(card)
        .and_then(|image| export(image, save_dir))
        .map_err(|problem| card_problem(card, problem))?;
    if files.is_empty() {
        return Err(ProfileError::NoFiles);
    }
    let bytes = files.iter().map(|file| file.data.len() as u64).sum();
    let (settings, profile_dir) = check_limits(ctx, profile, saves, bytes)?;
    Ok(BackupJob {
        profile_id: profile.id,
        profile_name: profile.name.clone(),
        folder: saves.backup_folder.clone(),
        profile_dir,
        handler: SaveHandler::Pcsx2Memcard {
            card: card.to_path_buf(),
            save_dir: save_dir.to_owned(),
        },
        settings,
        files: files.len(),
        bytes,
        missing: Vec::new(),
        unreadable: Vec::new(),
    })
}

/// Writes the backup: the card is read again (it may have changed since
/// the plan), the folder exported and zipped, then verified.
pub(crate) fn write_backup(
    request: &BackupRequest<'_>,
    card: &Path,
    save_dir: &str,
    observer: &mut dyn Observer,
) -> Result<WrittenBackup, ArchiveError> {
    let files = read_card(card)
        .and_then(|image| export(image, save_dir))
        .map_err(|error| match error {
            Problem::Io(source) if source.kind() == io::ErrorKind::NotFound => {
                ArchiveError::SourceMissing(card.to_path_buf())
            }
            Problem::Io(source) => ArchiveError::Io {
                path: card.to_path_buf(),
                source,
            },
            Problem::Card(error) => ArchiveError::Io {
                path: card.to_path_buf(),
                source: io::Error::new(io::ErrorKind::InvalidData, error),
            },
        })?;
    if files.is_empty() {
        return Err(ArchiveError::NoFiles);
    }

    let total: u64 = files.iter().map(|file| file.data.len() as u64).sum();
    let mut done = 0u64;
    let mut writer = ArchiveWriter::create(
        request.profile_dir,
        request.folder,
        request.now,
        request.compression,
    )?;
    for file in &files {
        if observer.is_cancelled() {
            return Err(ArchiveError::Cancelled);
        }
        writer.add_bytes(&format!("{save_dir}/{}", file.path), &file.data)?;
        done += file.data.len() as u64;
        observer.progress(done, total);
    }

    let card_text = card.to_string_lossy().into_owned();
    let mut extra = serde_json::Map::new();
    extra.insert(MANIFEST_SAVE_DIR.to_owned(), save_dir.into());
    let manifest = Manifest {
        schema: MANIFEST_SCHEMA,
        app: Some(APP_NAME.to_owned()),
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        created_at: Some(request.now.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()),
        profile_name: Some(request.profile_name.to_owned()),
        paths: vec![card_text],
        multiple_paths: Some(true),
        platform: Some(current_platform().to_owned()),
        handler: Some(Handler::Pcsx2.as_str().to_owned()),
        // The card is not stored: `sources` maps paths to archive entries.
        sources: Vec::new(),
        files: writer.entries().to_vec(),
        files_skipped: Vec::new(),
        extra,
    };
    let path = writer.finish(&manifest)?;
    Ok(WrittenBackup {
        path,
        manifest,
        bytes: done,
        skipped: Vec::new(),
        vanished: Vec::new(),
        links_not_followed: Vec::new(),
    })
}

// --------------------------------------------------------------- restore

/// A checked restore of one save folder into a memory card.
#[derive(Debug)]
pub struct Pcsx2Restore {
    archive_path: PathBuf,
    card: PathBuf,
    save_dir: String,
    files: Vec<SaveFile>,
    /// The time the restore was planned: the date of the new entries.
    now: Tod,
    archive_profile: Option<String>,
    /// The backup held a whole card (a 3.x Backup All): only the save
    /// folder was taken out of it.
    from_whole_card: bool,
}

impl Pcsx2Restore {
    pub fn archive_path(&self) -> &Path {
        &self.archive_path
    }

    pub fn card(&self) -> &Path {
        &self.card
    }

    pub fn save_dir(&self) -> &str {
        &self.save_dir
    }

    pub fn files(&self) -> usize {
        self.files.len()
    }

    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.data.len() as u64).sum()
    }

    /// The profile that made the backup, from its manifest.
    pub fn archive_profile(&self) -> Option<&str> {
        self.archive_profile.as_deref()
    }

    /// The backup is a whole card (3.x Backup All, group or auto-backup of
    /// this profile); only the save folder is restored from it.
    pub fn from_whole_card(&self) -> bool {
        self.from_whole_card
    }
}

/// Checks a restore of `archive` into the folder `save_dir` of `card`:
/// reads the backup, finds the save in it, and tries the restore on a
/// copy of the card in memory (names, room on the card). Writes nothing.
pub(crate) fn plan_restore(
    ctx: &AppContext,
    card: &Path,
    save_dir: &str,
    archive: &Path,
) -> Result<Pcsx2Restore, ProfileError> {
    let contents = read_archive(archive).map_err(ProfileError::Restore)?;
    if let Some(handler) = contents
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.handler.as_deref())
        && handler != Handler::Pcsx2.as_str()
        && handler != Handler::Generic.as_str()
    {
        return Err(ProfileError::Restore(RestoreError::UnsupportedHandler(
            handler.to_owned(),
        )));
    }
    let archive_profile = contents
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.profile_name.clone());
    let made_by_this_handler = contents
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.handler.as_deref())
        == Some(Handler::Pcsx2.as_str());
    let (files, from_whole_card) = save_in_archive(
        contents.entries,
        save_dir,
        made_by_this_handler,
        archive,
        card,
    )?;

    let now = Tod::from_unix_seconds(ctx.clock.now().timestamp().as_second());
    let image = read_card(card).map_err(|error| card_problem(card, error))?;
    let mut trial = MemoryCard::open(image).map_err(|source| ProfileError::Card {
        path: card.to_path_buf(),
        source,
    })?;
    trial
        .replace_folder(save_dir, &files, now)
        .map_err(|source| ProfileError::Card {
            path: card.to_path_buf(),
            source,
        })?;

    Ok(Pcsx2Restore {
        archive_path: archive.to_path_buf(),
        card: card.to_path_buf(),
        save_dir: save_dir.to_owned(),
        files,
        now,
        archive_profile,
        from_whole_card,
    })
}

/// Writes the save into the card. The card is read again: PCSX2 may have
/// written it since the plan (it should be closed during a restore).
pub(crate) fn run_restore(
    job: Pcsx2Restore,
    observer: &mut dyn Observer,
) -> Result<RestoreReport, RestoreFailure> {
    if observer.is_cancelled() {
        return Err(RestoreFailure::Archive(RestoreError::Cancelled));
    }
    let bytes = job.bytes();
    let io_failure = |source| RestoreFailure::Io {
        path: job.card.clone(),
        source,
    };
    let card_failure = |source| RestoreFailure::Card {
        path: job.card.clone(),
        source,
    };
    let image = fs::read(&job.card).map_err(io_failure)?;
    let mut card = MemoryCard::open(image).map_err(card_failure)?;
    card.replace_folder(&job.save_dir, &job.files, job.now)
        .map_err(card_failure)?;
    write_atomic(&job.card, &card.into_image(), Retry::DEFAULT).map_err(io_failure)?;
    observer.progress(bytes, bytes);
    Ok(RestoreReport {
        restored: vec![job.card],
        untouched: Vec::new(),
        files: job.files.len(),
        bytes,
        leftovers: Vec::new(),
    })
}

// --------------------------------------------------------------- helpers

enum Problem {
    Io(io::Error),
    Card(CardError),
}

fn read_card(card: &Path) -> Result<Vec<u8>, Problem> {
    fs::read(card).map_err(Problem::Io)
}

fn export(image: Vec<u8>, save_dir: &str) -> Result<Vec<SaveFile>, Problem> {
    MemoryCard::open(image)
        .and_then(|card| card.export_folder(save_dir))
        .map_err(Problem::Card)
}

fn card_problem(card: &Path, problem: Problem) -> ProfileError {
    match problem {
        Problem::Io(source) if source.kind() == io::ErrorKind::NotFound => {
            ProfileError::PathsMissing(vec![card.to_path_buf()])
        }
        Problem::Io(source) => ProfileError::Path {
            path: card.to_path_buf(),
            source,
        },
        Problem::Card(source) => ProfileError::Card {
            path: card.to_path_buf(),
            source,
        },
    }
}

/// The files of a backup (folders and the manifest left out) and its
/// manifest. Also read by the Ymir handler.
pub(crate) struct ArchiveContents {
    pub(crate) manifest: Option<Manifest>,
    pub(crate) entries: Vec<(String, Vec<u8>)>,
}

pub(crate) fn read_archive(archive: &Path) -> Result<ArchiveContents, RestoreError> {
    let file = File::open(archive).map_err(|source| RestoreError::Open {
        path: archive.to_path_buf(),
        source,
    })?;
    let mut zip = ZipArchive::new(file).map_err(|source| RestoreError::NotAZip {
        path: archive.to_path_buf(),
        source,
    })?;
    let mut manifest = None;
    let mut entries = Vec::new();
    let mut total = 0u64;
    for index in 0..zip.len() {
        let damaged = |entry: &str, detail: String| RestoreError::Damaged {
            entry: entry.to_owned(),
            detail,
        };
        let mut entry = zip
            .by_index(index)
            .map_err(|error| damaged(&format!("#{index}"), error.to_string()))?;
        let name = entry
            .name()
            .map_err(|error| damaged(&format!("#{index}"), error.to_string()))?
            .into_owned();
        if entry.is_dir() {
            continue;
        }
        let limit = if name == MANIFEST_PATH {
            MAX_MANIFEST_BYTES
        } else {
            MAX_ARCHIVE_BYTES.saturating_sub(total)
        };
        let mut data = Vec::new();
        (&mut entry)
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|error| damaged(&name, error.to_string()))?;
        if data.len() as u64 > limit {
            return Err(damaged(
                &name,
                "too large for a memory card save".to_owned(),
            ));
        }
        if name == MANIFEST_PATH {
            // As the Generic restore: a manifest that cannot be read is
            // ignored, the files are still there.
            manifest = std::str::from_utf8(&data)
                .ok()
                .and_then(|text| parse_manifest(text).ok());
            continue;
        }
        total += data.len() as u64;
        entries.push((name, data));
    }
    // The manifest has the SHA-256 of every file a 4.0 backup holds.
    if let Some(manifest) = &manifest {
        for (name, data) in &entries {
            let expected = manifest.files.iter().find(|file| file.path == *name);
            if let Some(expected) = expected
                && !expected
                    .sha256
                    .eq_ignore_ascii_case(&hex(&Sha256::digest(data)))
            {
                return Err(RestoreError::Damaged {
                    entry: name.clone(),
                    detail: "the checksum does not match the manifest".to_owned(),
                });
            }
        }
    }
    Ok(ArchiveContents { manifest, entries })
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Finds the save in a backup:
/// 1. a backup that is a whole card (3.x Backup All, groups, shortcuts and
///    auto-backup copied the card file, as `<its folder>/<card>.ps2`): the
///    save folder is taken out of that card;
/// 2. else, as the 3.x restore dialog: the files below a folder named like
///    the save folder;
/// 3. else, the files below the only folder of the backup.
///
/// Returns the files and whether they came from a whole card.
fn save_in_archive(
    entries: Vec<(String, Vec<u8>)>,
    save_dir: &str,
    made_by_this_handler: bool,
    archive: &Path,
    card: &Path,
) -> Result<(Vec<SaveFile>, bool), ProfileError> {
    let entries: Vec<(String, Vec<u8>)> = entries
        .into_iter()
        .filter(|(name, _)| top(name) != MANIFEST_FOLDER)
        .collect();

    // A single `.ps2` file that is a memory card. (3.x injected it into
    // the save folder as a file when the backup had no manifest.)
    if !made_by_this_handler
        && let [(name, image)] = entries.as_slice()
        && name.to_ascii_lowercase().ends_with(".ps2")
        && let Ok(whole) = MemoryCard::open(image.clone())
    {
        let files = whole
            .export_folder(save_dir)
            .map_err(|source| ProfileError::Card {
                path: archive.join(name),
                source,
            })?;
        return Ok((files, true));
    }

    let named: Vec<SaveFile> = below(&entries, |folder| folder.eq_ignore_ascii_case(save_dir));
    if !named.is_empty() {
        return Ok((named, false));
    }
    let mut tops: Vec<&str> = entries.iter().map(|(name, _)| top(name)).collect();
    tops.sort_unstable();
    tops.dedup();
    let all_in_folders = entries.iter().all(|(name, _)| name.contains('/'));
    if let [only] = tops.as_slice()
        && all_in_folders
    {
        let only = (*only).to_owned();
        return Ok((below(&entries, |folder| folder == only), false));
    }
    Err(ProfileError::Restore(RestoreError::NothingFor(
        card.to_path_buf(),
    )))
}

/// The first part of a zip entry name.
fn top(name: &str) -> &str {
    name.split('/').next().unwrap_or_default()
}

/// The files below the top folder `wanted` accepts, relative to it.
fn below(entries: &[(String, Vec<u8>)], wanted: impl Fn(&str) -> bool) -> Vec<SaveFile> {
    entries
        .iter()
        .filter_map(|(name, data)| {
            let (folder, rest) = name.split_once('/')?;
            (wanted(folder) && !rest.is_empty()).then(|| SaveFile {
                path: rest.to_owned(),
                data: data.clone(),
            })
        })
        .collect()
}
