//! Favorites, notes and locks, in the 3.x files of the configuration
//! folder: `favorites_status.json`, `profile_notes.json`,
//! `backup_notes.json`, `locked_backups.json`.
//!
//! Temporary home. The plan (`02-architettura-rust.md` §3.2) moves this
//! state into one `library.json` owned by `ss-store`; until that exists the
//! GUI reads the 3.x files here and writes favorites, profile notes and locks back **in
//! the 3.x format**, so 3.x and 4.0 keep agreeing on them. The notes of
//! backups are read only for now.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};
use ss_store::{LOCKED_BACKUPS_FILE_NAME, Retry, write_atomic};

use crate::error::ServiceError;

pub const FAVORITES_FILE_NAME: &str = "favorites_status.json";
pub const PROFILE_NOTES_FILE_NAME: &str = "profile_notes.json";
pub const BACKUP_NOTES_FILE_NAME: &str = "backup_notes.json";

/// Profile name → favorite. A missing or broken file means no favorites
/// (3.x does the same).
pub(crate) fn read_favorites(config_dir: &Path) -> BTreeMap<String, bool> {
    read_object(&config_dir.join(FAVORITES_FILE_NAME))
        .into_iter()
        .filter_map(|(name, value)| value.as_bool().map(|favorite| (name, favorite)))
        .collect()
}

/// Profile name → note text (empty notes are left out).
pub(crate) fn read_profile_notes(config_dir: &Path) -> BTreeMap<String, String> {
    text_values(read_object(&config_dir.join(PROFILE_NOTES_FILE_NAME)))
}

/// Notes of backups, keyed like 3.x: the full path of the zip, compared
/// without case and with `\` on Windows (Python `normcase(normpath())`).
#[derive(Debug, Default)]
pub(crate) struct BackupNotes(BTreeMap<String, String>);

impl BackupNotes {
    pub(crate) fn read(config_dir: &Path) -> Self {
        Self(
            text_values(read_object(&config_dir.join(BACKUP_NOTES_FILE_NAME)))
                .into_iter()
                .map(|(path, text)| (note_key(&path), text))
                .collect(),
        )
    }

    pub(crate) fn of(&self, archive: &Path) -> Option<&str> {
        self.0
            .get(&note_key(&archive.to_string_lossy()))
            .map(String::as_str)
    }
}

fn note_key(path: &str) -> String {
    if cfg!(windows) {
        path.replace('/', "\\").to_lowercase()
    } else {
        path.to_string()
    }
}

/// Sets or clears the favorite flag of a profile, like the 3.x star.
///
/// # Errors
/// The file cannot be written.
pub(crate) fn write_favorite(
    config_dir: &Path,
    profile_name: &str,
    favorite: bool,
) -> Result<(), ServiceError> {
    let path = config_dir.join(FAVORITES_FILE_NAME);
    let mut favorites = read_favorites(config_dir);
    if favorite {
        favorites.insert(profile_name.to_string(), true);
    } else {
        // 3.x writes `false`; removing the entry means the same and keeps
        // the file short.
        favorites.remove(profile_name);
    }
    // BTreeMap = sorted keys, as 3.x (`sort_keys=True`).
    let object: Map<String, Value> = favorites
        .into_iter()
        .map(|(name, favorite)| (name, Value::Bool(favorite)))
        .collect();
    write_json(&path, &Value::Object(object))
}

/// Saves the note of a profile or group, or removes it when `text` is
/// empty. Spaces around the text are dropped, as in 3.x.
///
/// # Errors
/// `profile_notes.json` exists but cannot be understood (3.x took it for
/// empty, so the next note erased all the others: test
/// `differs_from_3x_a_broken_notes_file_is_never_overwritten`), or the
/// file cannot be written.
pub(crate) fn write_profile_note(
    config_dir: &Path,
    profile_name: &str,
    text: &str,
) -> Result<(), ServiceError> {
    let path = config_dir.join(PROFILE_NOTES_FILE_NAME);
    let mut notes = read_strictly(&path)?;
    let text = text.trim();
    if text.is_empty() {
        if notes.remove(profile_name).is_none() {
            return Ok(());
        }
    } else {
        notes.insert(profile_name.to_string(), Value::String(text.to_string()));
    }
    notes.sort_keys();
    write_json(&path, &Value::Object(notes))
}

/// Locks `archive` for `profile_name` (one locked backup per profile), or
/// unlocks the profile with `None`. Like 3.x, the locked zip is also made
/// read-only, so it cannot be deleted by mistake outside SaveState.
///
/// # Errors
/// `locked_backups.json` exists but cannot be understood (it would lose
/// other locks), or a file cannot be written.
pub(crate) fn write_lock(
    config_dir: &Path,
    profile_name: &str,
    archive: Option<&Path>,
) -> Result<(), ServiceError> {
    let path = config_dir.join(LOCKED_BACKUPS_FILE_NAME);
    let mut root = read_strictly(&path)?;
    let locked = root
        .entry("locked")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(locked) = locked.as_object_mut() else {
        return Err(ServiceError::Io {
            path,
            source: io::Error::new(io::ErrorKind::InvalidData, "\"locked\" is not an object"),
        });
    };
    let previous = locked
        .get(profile_name)
        .and_then(Value::as_str)
        .map(PathBuf::from);
    match archive {
        Some(archive) => {
            locked.insert(
                profile_name.to_string(),
                Value::String(archive.to_string_lossy().into_owned()),
            );
        }
        None => {
            locked.remove(profile_name);
        }
    }
    write_json(&path, &Value::Object(root))?;

    // The read-only flag only helps; a failure here leaves the lock valid.
    if let Some(previous) = previous {
        let _ = set_read_only(&previous, false);
    }
    if let Some(archive) = archive {
        let _ = set_read_only(archive, true);
    }
    Ok(())
}

/// A renamed profile keeps its favorite star, its note and its locked
/// backup: the three files are keyed by profile name. 3.x moved only the
/// favorite, so the note and the lock were lost on rename (test
/// `differs_from_3x_rename_keeps_note_and_lock`). A file without the old
/// name is not written; a broken file is left alone.
///
/// # Errors
/// A file cannot be written.
pub(crate) fn rename_profile_entries(
    config_dir: &Path,
    old_name: &str,
    new_name: &str,
) -> Result<(), ServiceError> {
    for file in [FAVORITES_FILE_NAME, PROFILE_NOTES_FILE_NAME] {
        let path = config_dir.join(file);
        let Some(mut root) = fs::read(&path).ok().and_then(|bytes| parse_object(&bytes)) else {
            continue;
        };
        if move_key(&mut root, old_name, new_name) {
            if file == FAVORITES_FILE_NAME {
                // 3.x writes favorites with sorted keys.
                root.sort_keys();
            }
            write_json(&path, &Value::Object(root))?;
        }
    }
    let path = config_dir.join(LOCKED_BACKUPS_FILE_NAME);
    if let Some(mut root) = fs::read(&path).ok().and_then(|bytes| parse_object(&bytes))
        && let Some(Value::Object(locked)) = root.get_mut("locked")
        && move_key(locked, old_name, new_name)
    {
        write_json(&path, &Value::Object(root))?;
    }
    Ok(())
}

/// A deleted profile or group loses its favorite star and its note, so a
/// new profile with the same name starts clean. The locked backup and the
/// backup notes stay: they belong to the backups, which are kept. 3.x left
/// the star and the note behind (test
/// `differs_from_3x_a_deleted_profile_leaves_no_star_or_note`). A file
/// without the name is not written; a broken file is left alone.
///
/// # Errors
/// A file cannot be written.
pub(crate) fn remove_profile_entries(config_dir: &Path, name: &str) -> Result<(), ServiceError> {
    for file in [FAVORITES_FILE_NAME, PROFILE_NOTES_FILE_NAME] {
        let path = config_dir.join(file);
        let Some(mut root) = fs::read(&path).ok().and_then(|bytes| parse_object(&bytes)) else {
            continue;
        };
        if root.remove(name).is_some() {
            write_json(&path, &Value::Object(root))?;
        }
    }
    Ok(())
}

/// Moves `old` to `new` (replacing a stale `new`). False when `old` is absent.
fn move_key(object: &mut Map<String, Value>, old: &str, new: &str) -> bool {
    match object.remove(old) {
        Some(value) => {
            object.insert(new.to_string(), value);
            true
        }
        None => false,
    }
}

/// Clears the read-only flag before SaveState itself deletes a backup.
pub(crate) fn set_read_only(path: &Path, read_only: bool) -> io::Result<()> {
    let mut permissions = fs::metadata(path)?.permissions();
    if permissions.readonly() != read_only {
        // Only the read-only flag is touched, which is what 3.x changes too.
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(read_only);
        fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

/// The object in a file that will be written again: missing = empty, but
/// a broken file is an error, so nothing in it is lost.
fn read_strictly(path: &Path) -> Result<Map<String, Value>, ServiceError> {
    let failed = |source: io::Error| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    };
    match fs::read(path) {
        Ok(bytes) => parse_object(&bytes).ok_or_else(|| {
            failed(io::Error::new(
                io::ErrorKind::InvalidData,
                "not a JSON object",
            ))
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(source) => Err(failed(source)),
    }
}

fn read_object(path: &Path) -> Map<String, Value> {
    fs::read(path)
        .ok()
        .and_then(|bytes| parse_object(&bytes))
        .unwrap_or_default()
}

fn parse_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    let text = String::from_utf8_lossy(bytes);
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(object)) => Some(object),
        _ => None,
    }
}

fn text_values(object: Map<String, Value>) -> BTreeMap<String, String> {
    object
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::String(text) if !text.trim().is_empty() => Some((key, text)),
            _ => None,
        })
        .collect()
}

/// Writes JSON the way 3.x does (`indent=4`, `ensure_ascii=False`),
/// atomically.
fn write_json(path: &Path, value: &Value) -> Result<(), ServiceError> {
    let mut bytes = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut bytes, formatter);
    value
        .serialize(&mut serializer)
        .map_err(|error| ServiceError::Io {
            path: path.to_path_buf(),
            source: io::Error::other(error),
        })?;
    write_atomic(path, &bytes, Retry::default()).map_err(|source| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_are_written_sorted_with_four_spaces_like_3x() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_favorite(dir.path(), "Zeta", true).expect("write");
        write_favorite(dir.path(), "Alpha", true).expect("write");
        let text = fs::read_to_string(dir.path().join(FAVORITES_FILE_NAME)).expect("read");
        assert_eq!(text, "{\n    \"Alpha\": true,\n    \"Zeta\": true\n}");
        write_favorite(dir.path(), "Zeta", false).expect("write");
        assert_eq!(
            read_favorites(dir.path()).into_iter().collect::<Vec<_>>(),
            [("Alpha".to_string(), true)]
        );
    }

    #[test]
    fn notes_are_trimmed_sorted_and_removed_when_empty() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_profile_note(dir.path(), "Zeta", "  after the\nboss \n").expect("write");
        write_profile_note(dir.path(), "Alpha", "è finito").expect("write");
        let text = fs::read_to_string(dir.path().join(PROFILE_NOTES_FILE_NAME)).expect("read");
        assert_eq!(
            text,
            "{\n    \"Alpha\": \"è finito\",\n    \"Zeta\": \"after the\\nboss\"\n}"
        );
        write_profile_note(dir.path(), "Zeta", " \n ").expect("remove");
        write_profile_note(dir.path(), "Nobody", "").expect("nothing to remove");
        assert_eq!(
            read_profile_notes(dir.path())
                .into_keys()
                .collect::<Vec<_>>(),
            ["Alpha"]
        );
    }

    #[test]
    fn differs_from_3x_a_broken_notes_file_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join(PROFILE_NOTES_FILE_NAME);
        fs::write(&path, "{ broken").expect("write");
        assert!(write_profile_note(dir.path(), "Game", "x").is_err());
        assert_eq!(fs::read_to_string(&path).expect("read"), "{ broken");
    }

    #[test]
    fn a_lock_replaces_the_previous_one_and_keeps_other_profiles() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (first, second) = (dir.path().join("a.zip"), dir.path().join("b.zip"));
        fs::write(&first, "x").expect("write");
        fs::write(&second, "x").expect("write");
        fs::write(
            dir.path().join(LOCKED_BACKUPS_FILE_NAME),
            r#"{"locked": {"Other": "C:\\x.zip"}}"#,
        )
        .expect("write");

        write_lock(dir.path(), "Game", Some(&first)).expect("lock");
        assert!(fs::metadata(&first).expect("meta").permissions().readonly());
        write_lock(dir.path(), "Game", Some(&second)).expect("lock");
        assert!(!fs::metadata(&first).expect("meta").permissions().readonly());
        assert!(
            fs::metadata(&second)
                .expect("meta")
                .permissions()
                .readonly()
        );

        let locked = ss_store::read_locked_backups(dir.path());
        assert_eq!(locked.of("Game"), Some(second.as_path()));
        assert_eq!(locked.of("Other"), Some(Path::new(r"C:\x.zip")));

        write_lock(dir.path(), "Game", None).expect("unlock");
        assert_eq!(ss_store::read_locked_backups(dir.path()).of("Game"), None);
        assert!(
            !fs::metadata(&second)
                .expect("meta")
                .permissions()
                .readonly()
        );
    }

    #[test]
    fn a_broken_lock_file_is_never_overwritten() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join(LOCKED_BACKUPS_FILE_NAME), "{ broken").expect("write");
        assert!(write_lock(dir.path(), "Game", None).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join(LOCKED_BACKUPS_FILE_NAME)).expect("read"),
            "{ broken"
        );
    }

    #[test]
    fn backup_notes_match_paths_like_3x() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(
            dir.path().join(BACKUP_NOTES_FILE_NAME),
            r#"{"c:\\backups\\game\\backup_game_20261212_092000.zip": "before the boss", "x": "  "}"#,
        )
        .expect("write");
        let notes = BackupNotes::read(dir.path());
        if cfg!(windows) {
            assert_eq!(
                notes.of(Path::new(
                    r"C:\Backups\Game\Backup_Game_20261212_092000.zip"
                )),
                Some("before the boss")
            );
        }
        assert_eq!(notes.of(Path::new("x")), None);
    }
}
