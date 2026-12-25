//! File names of the backups: `Backup_<backup folder>_<YYYYMMDD_HHMMSS>.zip`
//! inside `<backup folder>/<profile folder>/`, as in 3.x.

use jiff::ZonedDateTime;
use jiff::civil::DateTime;
use ss_model::FolderName;

pub const BACKUP_PREFIX: &str = "Backup_";
pub const BACKUP_EXTENSION: &str = ".zip";
/// A backup being written is `<final name>.tmp`; 3.x lists only names that
/// end with `.zip`, so it never sees one.
pub const TEMPORARY_SUFFIX: &str = ".tmp";

const STAMP_FORMAT: &str = "%Y%m%d_%H%M%S";
/// Length of `YYYYMMDD_HHMMSS`.
const STAMP_LEN: usize = 15;

/// `Backup_<folder>_<YYYYMMDD_HHMMSS>.zip` for a backup made at `time`.
pub fn backup_file_name(folder: &FolderName, time: &ZonedDateTime) -> String {
    format!(
        "{BACKUP_PREFIX}{}_{}{BACKUP_EXTENSION}",
        folder.as_str(),
        time.strftime(STAMP_FORMAT)
    )
}

/// Names that 3.x lists and rotates: `Backup_*.zip`, exact case. A
/// `.zip.tmp` being written and other files in the folder are not backups.
pub fn is_backup_file_name(name: &str) -> bool {
    name.strip_prefix(BACKUP_PREFIX)
        .and_then(|rest| rest.strip_suffix(BACKUP_EXTENSION))
        .is_some()
}

/// A backup being written (or left behind by a crash): `Backup_*.zip.tmp`.
pub fn is_temporary_file_name(name: &str) -> bool {
    name.strip_suffix(TEMPORARY_SUFFIX)
        .is_some_and(is_backup_file_name)
}

/// Local time written in a backup name, when it ends with
/// `_YYYYMMDD_HHMMSS.zip` and the date is real.
pub fn time_in_name(name: &str) -> Option<DateTime> {
    let rest = name
        .strip_prefix(BACKUP_PREFIX)?
        .strip_suffix(BACKUP_EXTENSION)?;
    let split = rest.len().checked_sub(STAMP_LEN + 1)?;
    // `get` and not slicing: a name can end with non-ASCII letters.
    let (folder, stamp) = (rest.get(..split)?, rest.get(split..)?);
    let stamp = stamp.strip_prefix('_')?;
    if folder.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit() || b == b'_') {
        return None;
    }
    DateTime::strptime(STAMP_FORMAT, stamp).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_3x() {
        let time: ZonedDateTime = "2026-12-12T07:05:09+01:00[+01:00]".parse().expect("time");
        let folder = FolderName::from_profile_name("Lantern Keep");
        let name = backup_file_name(&folder, &time);
        assert_eq!(name, "Backup_Lantern Keep_20261212_070509.zip");
        assert!(is_backup_file_name(&name));
        assert!(!is_temporary_file_name(&name));
        assert!(is_temporary_file_name(&format!("{name}.tmp")));
        assert_eq!(
            time_in_name(&name),
            Some("2026-12-12T07:05:09".parse().expect("civil"))
        );
    }

    #[test]
    fn other_files_are_not_backups() {
        for name in [
            "backup_x_20261212_070509.zip",
            "Backup_x_20261212_070509.ZIP",
            "Backup_x_20261212_070509.zip.tmp",
            "notes.txt",
            "Backup_.zip.part",
        ] {
            assert!(!is_backup_file_name(name), "{name}");
        }
    }

    #[test]
    fn time_is_read_only_from_a_valid_stamp() {
        assert_eq!(time_in_name("Backup_x_20261312_070509.zip"), None);
        assert_eq!(time_in_name("Backup_x_renamed.zip"), None);
        assert_eq!(time_in_name("Backup__20261212_070509.zip"), None);
        // A folder name can contain underscores and digits.
        assert!(time_in_name("Backup_Game_2_20261212_070509.zip").is_some());
        assert_eq!(time_in_name("Backup_città_perduta_è_così.zip"), None);
    }
}
