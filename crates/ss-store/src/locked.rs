//! Locked backups of 3.x (`locked_backups.json` in the configuration
//! folder), read only. A locked backup is never deleted by the rotation and
//! does not count in it; each profile has at most one.
//!
//! The 3.x file: `{"locked": {"<profile name>": "<full path of the zip>"}}`.
//! 4.0 will keep locks, favorites and notes in one file (`library.json`,
//! with the GUI); until then this reader is enough for the rotation.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub const LOCKED_BACKUPS_FILE_NAME: &str = "locked_backups.json";

/// What `locked_backups.json` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockedBackups {
    /// Locked zip by profile name. Empty when the file does not exist.
    Known(BTreeMap<String, PathBuf>),
    /// The file exists but cannot be read or understood. The rotation must
    /// then delete nothing: it cannot know which backup is locked.
    Unreadable(String),
}

impl LockedBackups {
    /// The locked zip of a profile. `None` also when the file is unreadable.
    pub fn of(&self, profile_name: &str) -> Option<&Path> {
        match self {
            Self::Known(locked) => locked.get(profile_name).map(PathBuf::as_path),
            Self::Unreadable(_) => None,
        }
    }
}

/// Reads `<config dir>/locked_backups.json`.
pub fn read_locked_backups(config_dir: &Path) -> LockedBackups {
    let path = config_dir.join(LOCKED_BACKUPS_FILE_NAME);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return LockedBackups::Known(BTreeMap::new());
        }
        Err(error) => return LockedBackups::Unreadable(error.to_string()),
    };
    let text = String::from_utf8_lossy(&bytes);
    let value: Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(value) => value,
        Err(error) => return LockedBackups::Unreadable(error.to_string()),
    };
    let Some(locked) = value.get("locked").and_then(Value::as_object) else {
        return LockedBackups::Unreadable("no \"locked\" object".into());
    };
    let mut found = BTreeMap::new();
    for (name, path) in locked {
        // A value that is not a path could hide a lock: trust nothing.
        let Some(path) = path.as_str() else {
            return LockedBackups::Unreadable(format!("the lock of {name:?} is not a path"));
        };
        found.insert(name.clone(), PathBuf::from(path));
    }
    LockedBackups::Known(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> LockedBackups {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join(LOCKED_BACKUPS_FILE_NAME), text).expect("write");
        read_locked_backups(dir.path())
    }

    #[test]
    fn the_3x_file_is_read() {
        let locked = read(
            r#"{"locked": {"Lantern Keep": "D:\\Backups\\Lantern Keep\\Backup_Lantern Keep_20261201_101010.zip"}}"#,
        );
        assert_eq!(
            locked.of("Lantern Keep"),
            Some(Path::new(
                r"D:\Backups\Lantern Keep\Backup_Lantern Keep_20261201_101010.zip"
            ))
        );
        assert_eq!(locked.of("Star Courier"), None);
    }

    #[test]
    fn a_missing_file_means_no_locks() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(
            read_locked_backups(dir.path()),
            LockedBackups::Known(BTreeMap::new())
        );
    }

    #[test]
    fn a_broken_file_is_unreadable_not_empty() {
        for text in [
            "{ broken",
            "[]",
            r#"{"locked": []}"#,
            r#"{"locked": {"Game": 7}}"#,
        ] {
            assert!(matches!(read(text), LockedBackups::Unreadable(_)), "{text}");
        }
    }
}
