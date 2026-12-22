//! `auto_backup_state.json` in the configuration folder: which save folders
//! automatic backup found missing, and what the user was already told. It
//! is what makes one notification one, also across restarts.
//!
//! New in 4.0 and only a memory of the program: 3.x does not read it, the
//! mirror in the backup folder does not have it, and without it (deleted,
//! damaged) the only effect is one more notification.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ss_model::ProfileId;
use ss_scheduler::{MissingKind, MissingRecord};
use ss_store::{Retry, write_atomic};

use crate::error::ServiceError;
use crate::guard::check;
use crate::service::AppService;

pub const AUTO_BACKUP_STATE_FILE_NAME: &str = "auto_backup_state.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct StateFile {
    #[serde(default)]
    missing: Vec<Entry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    profile: String,
    path: PathBuf,
    since: String,
    #[serde(default)]
    told: Option<MissingKind>,
}

impl AppService {
    fn auto_backup_state_path(&self) -> PathBuf {
        self.store()
            .location()
            .dir
            .join(AUTO_BACKUP_STATE_FILE_NAME)
    }

    /// The missing save folders the last run of automatic backup knew.
    pub(crate) fn missing_saves(&self) -> Vec<MissingRecord> {
        read(&self.auto_backup_state_path())
    }

    /// Keeps them for the next run; without any the file is removed.
    pub(crate) fn keep_missing_saves(&self, records: &[MissingRecord]) {
        let path = self.auto_backup_state_path();
        let kept = check(self.sandbox(), &path).and_then(|()| {
            write(&path, records).map_err(|source| ServiceError::Io {
                path: path.clone(),
                source,
            })
        });
        if let Err(error) = kept {
            // Told again at the next start, nothing worse.
            tracing::warn!("The missing save folders cannot be remembered: {error}");
        }
    }
}

fn read(path: &Path) -> Vec<MissingRecord> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            tracing::warn!("{} cannot be read: {error}", path.display());
            return Vec::new();
        }
    };
    let state: StateFile = serde_json::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!("{} is damaged, not used: {error}", path.display());
        StateFile::default()
    });
    state
        .missing
        .into_iter()
        .filter_map(|entry| {
            Some(MissingRecord {
                profile: ProfileId::parse(&entry.profile)?,
                path: entry.path,
                since: entry.since.parse().ok()?,
                told: entry.told,
            })
        })
        .collect()
}

fn write(path: &Path, records: &[MissingRecord]) -> io::Result<()> {
    if records.is_empty() {
        return match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let state = StateFile {
        missing: records
            .iter()
            .map(|record| Entry {
                profile: record.profile.to_string(),
                path: record.path.clone(),
                since: record.since.to_string(),
                told: record.told,
            })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&state).map_err(io::Error::other)?;
    write_atomic(path, text.as_bytes(), Retry::DEFAULT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_read_back_and_a_damaged_file_is_empty() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(AUTO_BACKUP_STATE_FILE_NAME);
        assert_eq!(read(&path), []);
        let records = [
            MissingRecord {
                profile: ProfileId::from_name("Zelda", 0),
                path: PathBuf::from("D:/Saves/Zelda è"),
                since: "2026-12-22T10:00:00Z".parse().expect("time"),
                told: Some(MissingKind::Gone),
            },
            MissingRecord {
                profile: ProfileId::from_name("Usb", 0),
                path: PathBuf::from("E:/Saves"),
                since: "2026-12-20T10:00:00.5Z".parse().expect("time"),
                told: None,
            },
        ];
        write(&path, &records).expect("write");
        assert_eq!(read(&path), records);
        write(&path, &[]).expect("remove");
        assert!(!path.exists());
        write(&path, &[]).expect("nothing to remove");
        for damaged in ["", "{", "[]", r#"{"missing": 3}"#] {
            fs::write(&path, damaged).expect("damage");
            assert_eq!(read(&path), [], "{damaged}");
        }
        // One entry that makes no sense does not lose the others.
        fs::write(
            &path,
            r#"{"new": 1, "missing": [
                {"profile": "x", "path": "a", "since": "b"},
                {"profile": "2f1f0c1e-6a4b-4f0e-9d8c-0a1b2c3d4e5f", "path": "C:/S",
                 "since": "2026-12-22T10:00:00Z", "other": true}]}"#,
        )
        .expect("write");
        assert_eq!(read(&path).len(), 1);
    }
}
