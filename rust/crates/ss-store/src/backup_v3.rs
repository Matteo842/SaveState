//! Safety copy of the 3.x files before 4.0 changes any of them
//! (`02-architettura-rust.md` §3.2). Going back to 3.x means copying the
//! files of `backup-v3/<time>/` back into the configuration folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde_json::Value;
use ss_model::{
    PROFILES_FILE_NAME, PROFILES_FORMAT_VERSION, SETTINGS_FILE_NAME, SETTINGS_SCHEMA_VERSION,
};

use crate::stamp::file_stamp;

/// Folder inside the configuration folder that holds the copies.
pub const BACKUP_V3_DIR_NAME: &str = "backup-v3";

/// Every configuration file of 3.x. The portable pointer is not here: it
/// lives next to the program and 4.0 reads it as it is.
pub const FILES_3X: &[&str] = &[
    SETTINGS_FILE_NAME,
    PROFILES_FILE_NAME,
    "favorites_status.json",
    "cloud_settings.json",
    "locked_backups.json",
    "profile_notes.json",
    "backup_notes.json",
];

/// True when `<dir>/<file_name>` (`settings.json` or
/// `game_save_profiles.json`) exists and is not in the 4.0 layout yet. A file
/// that cannot be parsed counts as 3.x: copying one file too many is
/// harmless, missing one is not. Once 4.0 has written the file, this is false,
/// so each file triggers at most one copy; if 3.x writes it again (the user goes
/// back to 3.x for a while), the next 4.0 change makes a new copy.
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

/// Copies every file of [`FILES_3X`] found in `source_dir` into
/// `<config_dir>/backup-v3/<YYYYMMDD_HHMMSS>/`. The folder appears only when
/// it is complete (it is filled under a `.partial` name, then renamed).
/// Returns `None` when there was nothing to copy.
pub(crate) fn copy_3x_files(
    source_dir: &Path,
    config_dir: &Path,
    now: &ZonedDateTime,
) -> io::Result<Option<PathBuf>> {
    let present: Vec<&str> = FILES_3X
        .iter()
        .copied()
        .filter(|name| source_dir.join(name).is_file())
        .collect();
    if present.is_empty() {
        return Ok(None);
    }

    let parent = config_dir.join(BACKUP_V3_DIR_NAME);
    let target = free_name(&parent, &file_stamp(now));
    let partial = target.with_extension("partial");
    let result = (|| {
        fs::create_dir_all(&partial)?;
        for name in &present {
            fs::copy(source_dir.join(name), partial.join(name))?;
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

/// Copies the 3.x files of `config_dir` into `<config_dir>/backup-v3/<time>/`,
/// like the first 4.0 save of `settings.json` does. For files that
/// [`ConfigStore`](crate::ConfigStore) does not write itself, such as
/// `cloud_settings.json` (written by `ss-cloud`). Returns `None` when there
/// was nothing to copy.
///
/// # Errors
/// A file cannot be copied (then no partial folder is left).
pub fn backup_3x_files(config_dir: &Path, now: &ZonedDateTime) -> io::Result<Option<PathBuf>> {
    copy_3x_files(config_dir, config_dir, now)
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
