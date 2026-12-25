//! Safety copy of the 3.x files before 4.0 changes any of them
//! (`02-architettura-rust.md` §3.2). Going back to 3.x means copying what is
//! in `backup-v3/<time>/` back into the configuration folder.
//!
//! The window makes it at the first start ([`ConfigStore::safety_copy`]);
//! every save checks that it is there.
//!
//! [`ConfigStore::safety_copy`]: crate::ConfigStore::safety_copy

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde_json::Value;
use ss_model::{
    PROFILES_FILE_NAME, PROFILES_FORMAT_VERSION, SETTINGS_FILE_NAME, SETTINGS_SCHEMA_VERSION,
};

use crate::stamp::file_stamp;

/// Folder inside the configuration folder that holds the copies.
pub const BACKUP_V3_DIR_NAME: &str = "backup-v3";

/// Every configuration file of 3.x that 4.0 also writes. Not here:
/// - the portable pointer: it lives next to the program and 4.0 reads it as
///   it is;
/// - `google_drive_token.pickle`: 4.0 never touches it, so it is still there
///   when the user goes back, and a second copy of a login helps nobody.
pub const FILES_3X: &[&str] = &[
    SETTINGS_FILE_NAME,
    PROFILES_FILE_NAME,
    "favorites_status.json",
    CLOUD_SETTINGS_FILE_NAME,
    "locked_backups.json",
    "profile_notes.json",
    "backup_notes.json",
    "steam_cloud_cache.json",
];

const CLOUD_SETTINGS_FILE_NAME: &str = "cloud_settings.json";

/// The passwords 3.x writes into `cloud_settings.json`, 4.0 never.
const PASSWORD_KEYS: [&str; 3] = ["ftp_password", "webdav_password", "smb_password"];

/// Folders of 3.x that 4.0 also changes: the pictures the user chose (4.0
/// deletes one when its profile gets another).
pub const FOLDERS_3X: &[&str] = &["custom_icons"];

/// True when `<dir>/<file_name>` (`settings.json` or
/// `game_save_profiles.json`) exists and is not in the 4.0 layout yet. A file
/// that cannot be parsed counts as 3.x: copying one file too many is
/// harmless, missing one is not. Once 4.0 has written the file, this is false;
/// if 3.x writes it again (the user goes back to 3.x for a while), the next
/// 4.0 change makes a new copy.
pub(crate) fn is_3x_file(dir: &Path, file_name: &str) -> bool {
    let version_4x = if file_name == SETTINGS_FILE_NAME {
        SETTINGS_SCHEMA_VERSION
    } else {
        PROFILES_FORMAT_VERSION
    };
    let path = dir.join(file_name);
    match fs::read(&path) {
        Ok(bytes) => format_version(file_name, &bytes) < Some(version_4x),
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

/// `schema_version` of `settings.json`, `__metadata__.version` of the profile file.
fn format_version(file_name: &str, bytes: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let version = if file_name == SETTINGS_FILE_NAME {
        value.get("schema_version")
    } else {
        value
            .get("__metadata__")
            .and_then(|metadata| metadata.get("version"))
    };
    version.and_then(Value::as_i64)
}

/// The copy of the 3.x files of a configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyCopy {
    pub folder: PathBuf,
    /// False: an earlier start (or save) made it.
    pub made: bool,
}

impl SafetyCopy {
    /// Next to the copy, never inside it: what goes back to 3.x is only
    /// what 3.x had.
    fn told_file(&self) -> PathBuf {
        self.folder.with_extension("told")
    }

    /// The user already read where this copy is.
    pub fn is_told(&self) -> bool {
        self.told_file().exists()
    }

    /// # Errors
    /// The mark cannot be written: the user is told again next time.
    pub fn mark_told(&self) -> io::Result<()> {
        fs::write(self.told_file(), b"")
    }
}

/// The files that make `dir` a 3.x configuration, and so must be in a copy:
/// `settings.json` and the profile file while they are in the 3.x layout,
/// `cloud_settings.json` while it holds passwords (4.0 takes them out by
/// itself).
fn files_to_protect(dir: &Path) -> Vec<&'static str> {
    [SETTINGS_FILE_NAME, PROFILES_FILE_NAME]
        .into_iter()
        .filter(|name| is_3x_file(dir, name))
        .chain(has_clear_passwords(dir).then_some(CLOUD_SETTINGS_FILE_NAME))
        .collect()
}

fn has_clear_passwords(dir: &Path) -> bool {
    fs::read(dir.join(CLOUD_SETTINGS_FILE_NAME))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .is_some_and(|value| PASSWORD_KEYS.iter().any(|key| value.get(key).is_some()))
}

/// Without settings and profiles the other files say nothing about who wrote
/// them: they count as 3.x until there is a copy.
fn only_other_files(dir: &Path) -> bool {
    let any_of = |names: &[&str]| names.iter().any(|name| dir.join(name).is_file());
    !any_of(&[SETTINGS_FILE_NAME, PROFILES_FILE_NAME]) && any_of(FILES_3X)
}

/// The complete copies, from the oldest.
pub(crate) fn copies_in(parent: &Path) -> Vec<PathBuf> {
    let mut copies: Vec<PathBuf> = fs::read_dir(parent).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            // Not the `.partial` one of a copy that was interrupted.
            .filter(|path| path.is_dir() && path.extension().is_none())
            .collect()
    });
    copies.sort_unstable();
    copies
}

/// The newest complete copy that holds `names` exactly as they are in `dir`.
fn copy_with(parent: &Path, dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let same = |copy: &PathBuf, name: &str| {
        matches!(
            (fs::read(dir.join(name)), fs::read(copy.join(name))),
            (Ok(now), Ok(kept)) if now == kept
        )
    };
    copies_in(parent)
        .into_iter()
        .rev()
        .find(|copy| names.iter().all(|name| same(copy, name)))
}

/// What [`ensure_copy`] would do, without writing.
pub(crate) enum CopyState {
    /// Not a 3.x configuration (4.0 already saved it, or nothing is there).
    NotNeeded,
    There(PathBuf),
    Missing,
}

pub(crate) fn copy_state(source_dir: &Path, config_dir: &Path) -> CopyState {
    let copies = config_dir.join(BACKUP_V3_DIR_NAME);
    let names = files_to_protect(source_dir);
    if names.is_empty() {
        return if only_other_files(source_dir) && copies_in(&copies).is_empty() {
            CopyState::Missing
        } else {
            CopyState::NotNeeded
        };
    }
    copy_with(&copies, source_dir, &names).map_or(CopyState::Missing, CopyState::There)
}

/// Makes sure that a 3.x configuration in `source_dir` has its copy in
/// `<config_dir>/backup-v3/`. The same files are copied once, however many
/// times SaveState starts, and a copy is never written over: when 3.x was
/// used again in the meantime the new one gets its own folder.
pub(crate) fn ensure_copy(
    source_dir: &Path,
    config_dir: &Path,
    now: &ZonedDateTime,
) -> io::Result<Option<SafetyCopy>> {
    match copy_state(source_dir, config_dir) {
        CopyState::NotNeeded => Ok(None),
        CopyState::There(folder) => Ok(Some(SafetyCopy {
            folder,
            made: false,
        })),
        CopyState::Missing => Ok(copy_3x_files(source_dir, config_dir, now)?
            .map(|folder| SafetyCopy { folder, made: true })),
    }
}

/// Copies everything of [`FILES_3X`] and [`FOLDERS_3X`] found in `source_dir`
/// into `<config_dir>/backup-v3/<YYYYMMDD_HHMMSS>/`. The folder appears only
/// when it is complete and was read back (it is filled under a `.partial`
/// name, then renamed). Returns `None` when there was nothing to copy.
fn copy_3x_files(
    source_dir: &Path,
    config_dir: &Path,
    now: &ZonedDateTime,
) -> io::Result<Option<PathBuf>> {
    let mut present: Vec<PathBuf> = FILES_3X.iter().map(PathBuf::from).collect();
    present.retain(|name| source_dir.join(name).is_file());
    for folder in FOLDERS_3X {
        let entries = match fs::read_dir(source_dir.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            if entry.path().is_file() {
                present.push(Path::new(folder).join(entry.file_name()));
            }
        }
    }
    if present.is_empty() {
        return Ok(None);
    }

    let parent = config_dir.join(BACKUP_V3_DIR_NAME);
    let target = free_name(&parent, &file_stamp(now));
    let partial = target.with_extension("partial");
    let result = (|| {
        fs::create_dir_all(&partial)?;
        for name in &present {
            let copy = partial.join(name);
            if let Some(folder) = copy.parent() {
                fs::create_dir_all(folder)?;
            }
            copy_checked(&source_dir.join(name), &copy)?;
        }
        fs::rename(&partial, &target)
    })();
    match result {
        Ok(()) => Ok(Some(target)),
        Err(error) => {
            let _ = fs::remove_dir_all(&partial);
            Err(error)
        }
    }
}

/// Copies a file, waits until it is on the disk and reads both again: a full
/// or bad disk, or 3.x writing at that moment, is an error and not a bad copy.
fn copy_checked(from: &Path, to: &Path) -> io::Result<()> {
    let bytes = fs::read(from)?;
    let mut file = fs::File::create(to)?;
    // `cloud_settings.json` may hold passwords: as private as the original.
    #[cfg(unix)]
    file.set_permissions(fs::metadata(from)?.permissions())?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    if let Ok(time) = fs::metadata(from).and_then(|meta| meta.modified()) {
        let _ = file.set_modified(time);
    }
    drop(file);
    if fs::read(to)? != bytes || fs::read(from)? != bytes {
        return Err(io::Error::other(format!(
            "{} changed while it was being copied",
            from.display()
        )));
    }
    Ok(())
}

/// [`ConfigStore::safety_copy`](crate::ConfigStore::safety_copy) for who
/// already holds the configuration lock (`ss-cloud` saves
/// `cloud_settings.json`). Returns the copy only when it was made now.
///
/// # Errors
/// A file cannot be copied (then no partial folder is left).
pub fn backup_3x_files(config_dir: &Path, now: &ZonedDateTime) -> io::Result<Option<PathBuf>> {
    Ok(ensure_copy(config_dir, config_dir, now)?
        .filter(|copy| copy.made)
        .map(|copy| copy.folder))
}

/// `<parent>/<stamp>`, or `<stamp>-2`, `<stamp>-3`... when taken.
fn free_name(parent: &Path, stamp: &str) -> PathBuf {
    let mut candidate = parent.join(stamp);
    let mut n = 2;
    while candidate.exists() || candidate.with_extension("partial").exists() {
        candidate = parent.join(format!("{stamp}-{n}"));
        n += 1;
    }
    candidate
}
