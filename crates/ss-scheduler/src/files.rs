//! What the scheduler reads from the save folders: size and modification
//! time of every file (never the content, and never with a lock, so a game
//! writing its save is never disturbed), and the time of the newest backup.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ss_archive::list_backups;

/// Size and modification time of one file; `None` when it could not be
/// read (it vanished, or is being replaced).
pub(crate) type FileStamp = Option<(u64, SystemTime)>;

/// The state of the save files at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fingerprint {
    /// Every file under the save paths.
    files: BTreeMap<PathBuf, FileStamp>,
    /// Save paths that do not exist.
    missing: Vec<PathBuf>,
    /// The newest modification time of the files and folders (3.x counted
    /// folders too, so a deleted file counts as a change of its folder).
    newest: Option<SystemTime>,
    /// A folder could not be listed.
    unreadable_folder: bool,
}

impl Fingerprint {
    /// Reads `paths`. Symbolic links to folders are not followed (no
    /// loops); links to files are read through.
    pub fn read(paths: &[PathBuf]) -> Self {
        let mut print = Self::default();
        for path in paths {
            match fs::metadata(path) {
                Ok(meta) if meta.is_dir() => print.walk(path, &meta),
                Ok(meta) => {
                    print.note_time(&meta);
                    print.files.insert(path.clone(), stamp(&meta));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    print.missing.push(path.clone());
                }
                Err(_) => {
                    print.files.insert(path.clone(), None);
                }
            }
        }
        print
    }

    fn walk(&mut self, root: &Path, root_meta: &fs::Metadata) {
        self.note_time(root_meta);
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = fs::read_dir(&folder) else {
                self.unreadable_folder = true;
                continue;
            };
            for entry in entries {
                let Ok(entry) = entry else {
                    self.unreadable_folder = true;
                    continue;
                };
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    self.files.insert(path, None);
                    continue;
                };
                if kind.is_dir() {
                    if let Ok(meta) = entry.metadata() {
                        self.note_time(&meta);
                    }
                    folders.push(path);
                } else if kind.is_symlink() {
                    match fs::metadata(&path) {
                        Ok(meta) if meta.is_dir() => {}
                        Ok(meta) => {
                            self.note_time(&meta);
                            self.files.insert(path, stamp(&meta));
                        }
                        Err(_) => {
                            self.files.insert(path, None);
                        }
                    }
                } else {
                    let meta = entry.metadata();
                    if let Ok(meta) = &meta {
                        self.note_time(meta);
                    }
                    self.files.insert(path, meta.ok().as_ref().and_then(stamp));
                }
            }
        }
    }

    fn note_time(&mut self, meta: &fs::Metadata) {
        if let Ok(time) = meta.modified() {
            self.newest = self.newest.max(Some(time));
        }
    }

    /// Every file and folder could be read.
    pub fn is_complete(&self) -> bool {
        !self.unreadable_folder && self.files.values().all(Option::is_some)
    }

    /// Number of files seen.
    pub fn files(&self) -> usize {
        self.files.len()
    }

    pub(crate) fn newest(&self) -> Option<SystemTime> {
        self.newest
    }
}

fn stamp(meta: &fs::Metadata) -> FileStamp {
    meta.modified().ok().map(|time| (meta.len(), time))
}

/// The time in the name of the newest backup in `profile_dir` (the time
/// the backup was made), as an instant. `None` = no backup yet.
///
/// # Errors
/// The folder exists but cannot be listed.
pub(crate) fn newest_backup(
    profile_dir: &Path,
    time_zone: &TimeZone,
) -> io::Result<Option<Timestamp>> {
    let backups = list_backups(profile_dir, time_zone)?;
    Ok(backups
        .first()
        .and_then(|backup| time_zone.to_timestamp(backup.time).ok()))
}

/// The save files and the newest backup at the moment of the last backup
/// the scheduler made (or saw start, for a game session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mark {
    pub print: Fingerprint,
    pub newest_backup: Option<Timestamp>,
}

/// Why the saves count as changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    /// The profile has no backup yet.
    NoBackupYet,
    /// A file or folder is newer than the newest backup (the 3.x rule).
    NewerThanBackup,
    /// Size, time or list of files differs from the mark, even with an
    /// older time (a file copied with its time kept, a file deleted).
    DiffersFromMark,
    /// The backup folder is shared with another profile and this run has
    /// no mark yet: one backup, to have one.
    SharedFolderFirstLook,
}

/// Whether the saves changed since the last backup.
///
/// The 3.x rule (a file newer than the newest backup) misses a save
/// copied in with its old time kept (Steam Cloud, a restore by hand) and a
/// deleted file in a single-file profile. The mark of the last backup made
/// by the scheduler catches those; it counts only while no other backup
/// came after it (a manual backup is a new reference).
///
/// With a backup folder shared by two profiles the newest backup may be
/// the other profile's: only the mark counts.
pub(crate) fn changed(
    print: &Fingerprint,
    newest_backup: Option<Timestamp>,
    mark: Option<&Mark>,
    shared_folder: bool,
) -> Option<Change> {
    let Some(backup) = newest_backup else {
        return Some(Change::NoBackupYet);
    };
    if shared_folder {
        return match mark {
            Some(mark) => (mark.print != *print).then_some(Change::DiffersFromMark),
            None => Some(Change::SharedFolderFirstLook),
        };
    }
    // The name holds whole seconds, so the file time is cut to whole
    // seconds too: a save written earlier in the second of the backup is
    // in it, not newer (else every such backup was made twice). A save
    // written later in that same second is left to the mark.
    let newer = print
        .newest()
        .and_then(|time| Timestamp::try_from(time).ok())
        .is_some_and(|time| time.as_second() > backup.as_second());
    if newer {
        return Some(Change::NewerThanBackup);
    }
    match mark {
        Some(mark) if mark.newest_backup == newest_backup && mark.print != *print => {
            Some(Change::DiffersFromMark)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn sys(time: Timestamp) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(u64::try_from(time.as_second()).unwrap())
    }

    fn set_time(path: &Path, time: SystemTime) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn a_fingerprint_sees_size_time_new_and_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("save");
        fs::create_dir_all(save.join("slot")).unwrap();
        fs::write(save.join("slot/a.sav"), b"one").unwrap();
        let paths = vec![save.clone()];
        let first = Fingerprint::read(&paths);
        assert_eq!(first.files(), 1);
        assert!(first.is_complete());
        assert_eq!(first, Fingerprint::read(&paths));

        fs::write(save.join("slot/a.sav"), b"three").unwrap();
        let second = Fingerprint::read(&paths);
        assert_ne!(first, second);

        fs::write(save.join("b.sav"), b"x").unwrap();
        let third = Fingerprint::read(&paths);
        assert_eq!(third.files(), 2);
        fs::remove_file(save.join("b.sav")).unwrap();
        assert_ne!(third, Fingerprint::read(&paths));
    }

    #[test]
    fn a_missing_path_is_noted() {
        let dir = tempfile::tempdir().unwrap();
        let print = Fingerprint::read(&[dir.path().join("gone")]);
        assert_eq!(print.files(), 0);
        assert_eq!(print.missing.len(), 1);
        assert_eq!(print.newest(), None);
    }

    #[test]
    fn no_backup_yet_is_a_change() {
        assert_eq!(
            changed(&Fingerprint::default(), None, None, false),
            Some(Change::NoBackupYet)
        );
    }

    #[test]
    fn a_file_newer_than_the_backup_is_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.sav");
        fs::write(&file, b"x").unwrap();
        let backup: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
        set_time(&file, sys(backup) - Duration::from_secs(60));
        let print = Fingerprint::read(std::slice::from_ref(&file));
        assert_eq!(changed(&print, Some(backup), None, false), None);
        set_time(&file, sys(backup) + Duration::from_secs(60));
        let print = Fingerprint::read(&[file]);
        assert_eq!(
            changed(&print, Some(backup), None, false),
            Some(Change::NewerThanBackup)
        );
    }

    /// The backup name holds whole seconds (`..._100000.zip` for a backup
    /// at 10:00:00.8): a save written at 10:00:00.5 is in that backup.
    #[test]
    fn a_save_from_the_second_of_the_backup_is_not_newer() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.sav");
        fs::write(&file, b"x").unwrap();
        let backup: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
        set_time(&file, sys(backup) + Duration::from_millis(500));
        let print = Fingerprint::read(std::slice::from_ref(&file));
        assert_eq!(changed(&print, Some(backup), None, false), None);
        set_time(&file, sys(backup) + Duration::from_secs(1));
        let print = Fingerprint::read(&[file]);
        assert_eq!(
            changed(&print, Some(backup), None, false),
            Some(Change::NewerThanBackup)
        );
    }

    #[test]
    fn differs_from_3x_a_save_copied_in_with_an_old_time_is_a_change() {
        // 3.x only compared times: a newer save that Steam Cloud downloads
        // with its original (older) time was never backed up.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.sav");
        fs::write(&file, b"old").unwrap();
        let backup: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
        let before = sys(backup) - Duration::from_hours(2);
        set_time(&file, before);
        let mark = Mark {
            print: Fingerprint::read(std::slice::from_ref(&file)),
            newest_backup: Some(backup),
        };
        fs::write(&file, b"newer save").unwrap();
        set_time(&file, before + Duration::from_hours(1));
        let print = Fingerprint::read(&[file]);
        assert_eq!(
            changed(&print, Some(backup), Some(&mark), false),
            Some(Change::DiffersFromMark)
        );
    }

    #[test]
    fn a_manual_backup_after_the_mark_is_the_new_reference() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.sav");
        fs::write(&file, b"old").unwrap();
        let first: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
        let manual: Timestamp = "2026-12-20T11:00:00Z".parse().unwrap();
        set_time(&file, sys(first) - Duration::from_hours(1));
        let mark = Mark {
            print: Fingerprint::read(std::slice::from_ref(&file)),
            newest_backup: Some(first),
        };
        fs::write(&file, b"changed, then backed up by hand").unwrap();
        set_time(&file, sys(first) + Duration::from_mins(10));
        let print = Fingerprint::read(&[file]);
        assert_eq!(changed(&print, Some(manual), Some(&mark), false), None);
    }

    #[test]
    fn a_shared_backup_folder_only_trusts_the_mark() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.sav");
        fs::write(&file, b"x").unwrap();
        let other_profiles_backup: Timestamp = "2099-01-01T00:00:00Z".parse().unwrap();
        let print = Fingerprint::read(std::slice::from_ref(&file));
        // No mark yet: one backup to have one.
        assert_eq!(
            changed(&print, Some(other_profiles_backup), None, true),
            Some(Change::SharedFolderFirstLook)
        );
        let mark = Mark {
            print: print.clone(),
            newest_backup: None,
        };
        assert_eq!(
            changed(&print, Some(other_profiles_backup), Some(&mark), true),
            None
        );
        fs::write(&file, b"changed").unwrap();
        let print = Fingerprint::read(&[file]);
        assert_eq!(
            changed(&print, Some(other_profiles_backup), Some(&mark), true),
            Some(Change::DiffersFromMark)
        );
    }

    #[test]
    fn the_newest_backup_comes_from_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let tz = TimeZone::UTC;
        assert_eq!(newest_backup(dir.path(), &tz).unwrap(), None);
        fs::write(dir.path().join("Backup_Game_20261220_100000.zip"), b"").unwrap();
        fs::write(dir.path().join("Backup_Game_20261220_120000.zip"), b"").unwrap();
        fs::write(dir.path().join("notes.txt"), b"").unwrap();
        assert_eq!(
            newest_backup(dir.path(), &tz).unwrap(),
            Some("2026-12-20T12:00:00Z".parse().unwrap())
        );
    }
}
