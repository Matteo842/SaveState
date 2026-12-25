//! The `.savestate` mirror: a copy of the configuration inside the backup
//! folder, so after a reinstall or on a new PC it is found next to the backups.
//!
//! Only [`ConfigStore`](crate::ConfigStore) writes it, right after the main
//! file was written, from the same bytes. It holds `settings.json` and
//! `game_save_profiles.json` only: never passwords or tokens.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;

use crate::atomic::{Retry, write_atomic};
use crate::stamp::file_stamp;

/// Writes `<dir>/<file_name>` and, when `keep_snapshots > 0`, a timestamped
/// copy `<stem>-<YYYYMMDD_HHMMSS>.json`; only the newest `keep_snapshots`
/// copies are kept (3.x `_mirror_json_to_backup_root`). Returns the path of
/// the snapshot written, if any.
pub(crate) fn write_mirror(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
    keep_snapshots: u32,
    now: &ZonedDateTime,
    retry: Retry,
) -> io::Result<Option<PathBuf>> {
    fs::create_dir_all(dir)?;
    write_atomic(&dir.join(file_name), bytes, retry)?;
    if keep_snapshots == 0 {
        return Ok(None);
    }

    let stem = Path::new(file_name)
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let snapshot = dir.join(format!("{stem}-{}.json", file_stamp(now)));
    write_atomic(&snapshot, bytes, retry)?;
    remove_old_snapshots(dir, &stem, keep_snapshots);
    Ok(Some(snapshot))
}

/// Names sort by time because the stamp is `YYYYMMDD_HHMMSS`. Best effort,
/// as in 3.x: a copy that cannot be removed stays.
fn remove_old_snapshots(dir: &Path, stem: &str, keep: u32) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!("{stem}-");
    let mut snapshots: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        // Exact comparison, as 3.x: only names this code writes.
        .filter(|name| {
            name.strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(".json"))
                .is_some()
        })
        .collect();
    snapshots.sort_unstable_by(|a, b| b.cmp(a));
    let keep = usize::try_from(keep).unwrap_or(usize::MAX);
    for old in snapshots.iter().skip(keep) {
        let _ = fs::remove_file(dir.join(old));
    }
}

/// True when both paths name the same existing folder.
pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}
