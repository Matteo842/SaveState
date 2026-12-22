//! [`ConfigStore`]: reads `settings.json` and `game_save_profiles.json` from
//! the folder chosen by [`ConfigLocation::resolve`], and writes them back
//! safely: lock between processes, copy of the 3.x files first, atomic write,
//! then the mirror.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use jiff::ZonedDateTime;
use ss_model::{
    InvalidSetting, LoadedProfiles, ModelError, PROFILES_FILE_NAME, ProfileIssue, ProfileSet,
    ProfilesFormat, SETTINGS_FILE_NAME, Settings, WriteInfo, read_profiles, read_settings,
    write_profiles, write_settings,
};

use crate::atomic::{Retry, write_atomic};
use crate::backup_v3::{
    BACKUP_V3_DIR_NAME, CopyState, SafetyCopy, copies_in, copy_state, ensure_copy, is_3x_file,
};
use crate::changes;
use crate::location::{BACKUP_CONFIG_DIR_NAME, ConfigLocation, LocationKind};
use crate::mirror::{same_dir, write_mirror};
use crate::stamp::{file_stamp, iso_stamp, modified_local};

/// Lock file in the configuration folder, held while a file is saved.
pub const LOCK_FILE_NAME: &str = "config.lock";

/// Program name written in `__metadata__.app`.
pub const APP_NAME: &str = concat!("SaveState ", env!("CARGO_PKG_VERSION"));

/// How long a save waits for another SaveState (GUI, CLI, shortcut) that is
/// saving at the same moment.
const LOCK_WAIT: Duration = Duration::from_secs(10);
const LOCK_POLL: Duration = Duration::from_millis(20);

/// What was found when a configuration file was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileStatus {
    /// Read; problems inside the file, if any, are listed apart
    /// ([`ConfigStore::invalid_settings`], [`ConfigStore::profile_issues`]).
    Read,
    /// The file does not exist yet.
    Missing,
    /// Not valid JSON, or not the expected shape. Defaults are used. When
    /// `copy` is set, the broken file was copied there and the next save
    /// replaces it; when it is `None` the copy failed (or the folder is
    /// read-only) and saving is refused, so the broken file is not lost.
    Corrupt {
        detail: String,
        copy: Option<PathBuf>,
    },
    /// Written by a newer SaveState: kept as it is, saving is refused.
    TooNew { version: i64 },
    /// The file exists but cannot be read (permissions, disk error): saving
    /// is refused.
    Unreadable { detail: String },
}

impl FileStatus {
    fn allows_write(&self) -> bool {
        match self {
            Self::Read | Self::Missing => true,
            Self::Corrupt { copy, .. } => copy.is_some(),
            Self::TooNew { .. } | Self::Unreadable { .. } => false,
        }
    }
}

/// What happened to the mirror after a save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MirrorOutcome {
    Written {
        path: PathBuf,
        snapshot: Option<PathBuf>,
    },
    /// Portable mode: the configuration already is in the backup folder.
    SameFolder,
    /// The main file could not be read when SaveState started (missing or
    /// broken) and a mirror already exists: the mirror may be the only good
    /// copy, so it is kept as it is for the whole session.
    KeptOld { path: PathBuf },
    /// The main file is saved; only the mirror failed (3.x only warns too).
    Failed { path: PathBuf, detail: String },
}

/// Result of a successful save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    pub path: PathBuf,
    /// Copy of the 3.x files made right before this save, if any.
    pub backup_v3: Option<PathBuf>,
    pub mirror: MirrorOutcome,
}

impl SaveReport {
    /// The copy in the backup folder is the way back after a lost disk:
    /// the log tells when it is not made.
    fn log(&self) {
        match &self.mirror {
            MirrorOutcome::Written { path, .. } => {
                tracing::debug!("Saved {}, copy in {}", self.path.display(), path.display());
            }
            MirrorOutcome::SameFolder => tracing::debug!("Saved {}", self.path.display()),
            MirrorOutcome::KeptOld { path } => tracing::warn!(
                "Saved {}; the old copy in {} is kept, it may be the only good one",
                self.path.display(),
                path.display()
            ),
            MirrorOutcome::Failed { path, detail } => tracing::warn!(
                "Saved {}, but not its copy in {}: {detail}",
                self.path.display(),
                path.display()
            ),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the configuration in {0} is read-only (3.x fallback folder)")]
    ReadOnlyLocation(PathBuf),
    #[error("{path} is not saved: it could not be read and is kept as it is ({status:?})")]
    NotWritable { path: PathBuf, status: FileStatus },
    #[error("another SaveState is saving the configuration in {0}")]
    Locked(PathBuf),
    #[error("copy of the 3.x files into {dir} failed: {source}")]
    BackupV3 {
        dir: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Model(#[from] ModelError),
}

/// The configuration of one SaveState run.
#[derive(Debug)]
pub struct ConfigStore {
    location: ConfigLocation,
    default_backup_dir: PathBuf,
    retry: Retry,
    settings: Settings,
    invalid_settings: Vec<InvalidSetting>,
    settings_status: FileStatus,
    profiles: ProfileSet,
    profile_issues: Vec<ProfileIssue>,
    profiles_format: Option<ProfilesFormat>,
    profiles_status: FileStatus,
    /// The mirror may be replaced only by data that started from a main file
    /// that was read correctly in this session.
    settings_read_at_open: bool,
    profiles_read_at_open: bool,
}

impl ConfigStore {
    /// Reads both files. Nothing here fails: each problem becomes a
    /// [`FileStatus`]. A broken file is copied aside as
    /// `<name>.corrupt-<time of the file>` (one copy per broken version) unless
    /// the location is read-only. `default_backup_dir` is used when the
    /// settings name no backup folder; in portable mode the pointer's folder
    /// is used instead.
    pub fn open(location: ConfigLocation, default_backup_dir: &Path) -> Self {
        let default_backup_dir = match &location.kind {
            LocationKind::Portable { backup_root, .. } => backup_root.clone(),
            _ => default_backup_dir.to_path_buf(),
        };
        let may_copy = !location.kind.is_read_only();
        let (settings_status, settings, invalid_settings) =
            read_settings_file(&location.dir, &default_backup_dir, may_copy);
        let (profiles_status, loaded) = read_profiles_file(&location.dir, may_copy);
        let (profiles, profile_issues, profiles_format) = split_loaded(loaded);
        Self {
            settings_read_at_open: settings_status == FileStatus::Read,
            profiles_read_at_open: profiles_status == FileStatus::Read,
            location,
            default_backup_dir,
            retry: Retry::DEFAULT,
            settings,
            invalid_settings,
            settings_status,
            profiles,
            profile_issues,
            profiles_format,
            profiles_status,
        }
    }

    /// Changes how often a busy file is retried (tests use no pause).
    #[must_use]
    pub fn with_retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }

    pub fn location(&self) -> &ConfigLocation {
        &self.location
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn settings_status(&self) -> &FileStatus {
        &self.settings_status
    }

    /// Fields of `settings.json` that had an unusable value (default used).
    pub fn invalid_settings(&self) -> &[InvalidSetting] {
        &self.invalid_settings
    }

    pub fn profiles(&self) -> &ProfileSet {
        &self.profiles
    }

    pub fn profiles_status(&self) -> &FileStatus {
        &self.profiles_status
    }

    pub fn profile_issues(&self) -> &[ProfileIssue] {
        &self.profile_issues
    }

    /// Layout of the profile file that was read (`None` if it was not read).
    pub fn profiles_format(&self) -> Option<ProfilesFormat> {
        self.profiles_format
    }

    /// The very first start: no `settings.json` in `AppData` (or in
    /// `--config-dir`). A broken file is not a first launch, unlike 3.x
    /// (bug 11). In portable mode a missing file is not a first launch
    /// either: the backup drive is probably not connected yet.
    pub fn is_first_launch(&self) -> bool {
        self.settings_status == FileStatus::Missing
            && matches!(
                self.location.kind,
                LocationKind::AppData | LocationKind::Explicit
            )
    }

    /// Changes the settings and saves them. Under the lock the file is read
    /// again first, so a change saved meanwhile by another SaveState is the
    /// starting point, not lost.
    ///
    /// # Errors
    /// See [`StoreError`]; on error the configuration files are unchanged
    /// (only `config.lock` and a new `backup-v3/` copy may have appeared).
    pub fn update_settings(
        &mut self,
        now: &ZonedDateTime,
        change: impl FnOnce(&mut Settings),
    ) -> Result<SaveReport, StoreError> {
        self.check_writable_location()?;
        let _lock = self.lock()?;
        let (status, mut settings, invalid) =
            read_settings_file(&self.location.dir, &self.default_backup_dir, true);
        let path = self.location.dir.join(SETTINGS_FILE_NAME);
        if !status.allows_write() {
            return Err(StoreError::NotWritable { path, status });
        }
        let before = write_settings(&settings)?;
        change(&mut settings);
        let text = write_settings(&settings)?;
        // The mirror goes into the backup folder of the new settings.
        let mirror_dir = settings.backup_base_dir.join(BACKUP_CONFIG_DIR_NAME);
        let report = self.save_file(
            SETTINGS_FILE_NAME,
            text.as_bytes(),
            now,
            &mirror_dir,
            0,
            self.settings_read_at_open,
        )?;
        self.settings = settings;
        self.invalid_settings = invalid;
        self.settings_status = FileStatus::Read;
        if text != before {
            changes::log(&changes::settings_changes(&before, &text));
        }
        report.log();
        Ok(report)
    }

    /// Changes the profiles and saves them, like [`Self::update_settings`].
    ///
    /// # Errors
    /// See [`StoreError`]. Two profiles with the same name are refused
    /// ([`ModelError::DuplicateName`]).
    pub fn update_profiles(
        &mut self,
        now: &ZonedDateTime,
        change: impl FnOnce(&mut ProfileSet),
    ) -> Result<SaveReport, StoreError> {
        self.check_writable_location()?;
        let _lock = self.lock()?;
        let (status, loaded) = read_profiles_file(&self.location.dir, true);
        let path = self.location.dir.join(PROFILES_FILE_NAME);
        if !status.allows_write() {
            return Err(StoreError::NotWritable { path, status });
        }
        let (mut profiles, issues, format) = split_loaded(loaded);
        let before = profiles.clone();
        change(&mut profiles);
        let saved_at = iso_stamp(now);
        let text = write_profiles(
            &profiles,
            &WriteInfo {
                saved_at: &saved_at,
                app: APP_NAME,
            },
        )?;
        let mirror_dir = self.settings.backup_base_dir.join(BACKUP_CONFIG_DIR_NAME);
        let report = self.save_file(
            PROFILES_FILE_NAME,
            text.as_bytes(),
            now,
            &mirror_dir,
            self.settings.mirror_rotation_keep,
            self.profiles_read_at_open,
        )?;
        self.profiles = profiles;
        self.profile_issues = issues;
        self.profiles_format = format;
        self.profiles_status = FileStatus::Read;
        changes::log(&changes::profile_changes(&before, &self.profiles));
        report.log();
        Ok(report)
    }

    /// The copy of the 3.x files, made now when it is not there yet. Every
    /// change of the configuration comes after this. `None`: this is not a
    /// 3.x configuration (any more), or its folder is only read.
    ///
    /// # Errors
    /// [`StoreError::BackupV3`]: the copy cannot be made. Nothing may be
    /// changed then.
    pub fn safety_copy(&self, now: &ZonedDateTime) -> Result<Option<SafetyCopy>, StoreError> {
        self.safety_copy_of(&self.location.dir, now)
    }

    /// The newest copy in `backup-v3/`, also when 4.0 has saved every file
    /// since then.
    pub fn last_safety_copy(&self) -> Option<SafetyCopy> {
        let folder = copies_in(&self.location.dir.join(BACKUP_V3_DIR_NAME)).pop()?;
        Some(SafetyCopy {
            folder,
            made: false,
        })
    }

    /// The same for the 3.x files of another folder (the mirror in the
    /// backup folder, before they are imported): the copy goes into the
    /// `backup-v3/` of this configuration.
    ///
    /// # Errors
    /// See [`ConfigStore::safety_copy`].
    pub fn safety_copy_of(
        &self,
        source: &Path,
        now: &ZonedDateTime,
    ) -> Result<Option<SafetyCopy>, StoreError> {
        if self.location.kind.is_read_only() {
            return Ok(None);
        }
        let dir = &self.location.dir;
        match copy_state(source, dir) {
            CopyState::NotNeeded => Ok(None),
            CopyState::There(folder) => Ok(Some(SafetyCopy {
                folder,
                made: false,
            })),
            CopyState::Missing => {
                // Looked at again under the lock: another SaveState may have
                // made it meanwhile.
                let _lock = self.lock()?;
                self.copied(ensure_copy(source, dir, now))
            }
        }
    }

    fn copied<T>(&self, result: io::Result<T>) -> Result<T, StoreError> {
        result.map_err(|source| StoreError::BackupV3 {
            dir: self.location.dir.join(BACKUP_V3_DIR_NAME),
            source,
        })
    }

    fn check_writable_location(&self) -> Result<(), StoreError> {
        if self.location.kind.is_read_only() {
            return Err(StoreError::ReadOnlyLocation(self.location.dir.clone()));
        }
        Ok(())
    }

    /// The steps of every save, in order: copy of the 3.x files (only when
    /// the file about to be replaced is still a 3.x file), atomic write, mirror.
    fn save_file(
        &self,
        file_name: &str,
        bytes: &[u8],
        now: &ZonedDateTime,
        mirror_dir: &Path,
        keep_snapshots: u32,
        read_at_open: bool,
    ) -> Result<SaveReport, StoreError> {
        let dir = self.location.dir.clone();
        let backup_v3 = if is_3x_file(&dir, file_name) {
            self.copied(ensure_copy(&dir, &dir, now))?
                .filter(|copy| copy.made)
                .map(|copy| copy.folder)
        } else {
            None
        };

        let path = dir.join(file_name);
        write_atomic(&path, bytes, self.retry).map_err(|source| StoreError::Io {
            path: path.clone(),
            source,
        })?;

        let mirror_path = mirror_dir.join(file_name);
        let mirror = if same_dir(mirror_dir, &dir) {
            MirrorOutcome::SameFolder
        } else if !read_at_open && mirror_path.exists() {
            MirrorOutcome::KeptOld { path: mirror_path }
        } else {
            match write_mirror(
                mirror_dir,
                file_name,
                bytes,
                keep_snapshots,
                now,
                self.retry,
            ) {
                Ok(snapshot) => MirrorOutcome::Written {
                    path: mirror_path,
                    snapshot,
                },
                Err(error) => MirrorOutcome::Failed {
                    path: mirror_path,
                    detail: error.to_string(),
                },
            }
        };
        Ok(SaveReport {
            path,
            backup_v3,
            mirror,
        })
    }

    /// Exclusive lock on `config.lock`, waiting up to [`LOCK_WAIT`]. Released
    /// when the returned file is dropped. Where the file system has no locks
    /// (some network drives) the save goes on without one.
    fn lock(&self) -> Result<Option<File>, StoreError> {
        let dir = &self.location.dir;
        let io_error = |source| StoreError::Io {
            path: dir.join(LOCK_FILE_NAME),
            source,
        };
        fs::create_dir_all(dir).map_err(io_error)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK_FILE_NAME))
            .map_err(io_error)?;
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(LOCK_POLL);
                }
                Err(TryLockError::WouldBlock) => return Err(StoreError::Locked(dir.clone())),
                Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Unsupported => {
                    return Ok(None);
                }
                Err(TryLockError::Error(error)) => return Err(io_error(error)),
            }
        }
    }
}

/// Raw content of a configuration file, before it is parsed.
enum Raw {
    Missing,
    Text(String),
    NotUtf8,
    Unreadable(io::Error),
}

fn read_raw(path: &Path) -> Raw {
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            // A byte order mark (old Notepad) makes 3.x see a broken file;
            // 4.0 skips it.
            Ok(text) => Raw::Text(text.trim_start_matches('\u{feff}').to_owned()),
            Err(_) => Raw::NotUtf8,
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Raw::Missing,
        Err(error) => Raw::Unreadable(error),
    }
}

/// Status for a file whose content cannot be used.
fn broken(path: &Path, detail: String, may_copy: bool) -> FileStatus {
    let copy = if may_copy {
        copy_aside(path).ok()
    } else {
        None
    };
    FileStatus::Corrupt { detail, copy }
}

/// `<name>.corrupt-<YYYYMMDD_HHMMSS>` with the time of the broken file, as
/// 3.x: reading the same broken file again makes no second copy.
fn copy_aside(path: &Path) -> io::Result<PathBuf> {
    let stamp = file_stamp(&modified_local(path)?);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".corrupt-{stamp}"));
    let copy = path.with_file_name(name);
    if !copy.exists() {
        fs::copy(path, &copy)?;
    }
    Ok(copy)
}

fn status_for_model_error(path: &Path, error: &ModelError, may_copy: bool) -> FileStatus {
    match error {
        ModelError::UnsupportedVersion(version) => FileStatus::TooNew { version: *version },
        other => broken(path, other.to_string(), may_copy),
    }
}

fn status_for_raw(path: &Path, raw: Raw, may_copy: bool) -> Result<String, FileStatus> {
    match raw {
        Raw::Text(text) => Ok(text),
        Raw::Missing => Err(FileStatus::Missing),
        Raw::NotUtf8 => Err(broken(path, "not UTF-8 text".to_owned(), may_copy)),
        Raw::Unreadable(error) => Err(FileStatus::Unreadable {
            detail: error.to_string(),
        }),
    }
}

fn read_settings_file(
    dir: &Path,
    default_backup_dir: &Path,
    may_copy: bool,
) -> (FileStatus, Settings, Vec<InvalidSetting>) {
    let path = dir.join(SETTINGS_FILE_NAME);
    let defaults = || Settings::defaults(default_backup_dir.to_path_buf());
    let text = match status_for_raw(&path, read_raw(&path), may_copy) {
        Ok(text) => text,
        Err(status) => return (status, defaults(), Vec::new()),
    };
    match read_settings(&text, default_backup_dir) {
        Ok(loaded) => (FileStatus::Read, loaded.settings, loaded.invalid),
        Err(error) => (
            status_for_model_error(&path, &error, may_copy),
            defaults(),
            Vec::new(),
        ),
    }
}

fn read_profiles_file(dir: &Path, may_copy: bool) -> (FileStatus, Option<LoadedProfiles>) {
    let path = dir.join(PROFILES_FILE_NAME);
    let text = match status_for_raw(&path, read_raw(&path), may_copy) {
        Ok(text) => text,
        Err(status) => return (status, None),
    };
    match read_profiles(&text) {
        Ok(loaded) => (FileStatus::Read, Some(loaded)),
        Err(error) => (status_for_model_error(&path, &error, may_copy), None),
    }
}

fn split_loaded(
    loaded: Option<LoadedProfiles>,
) -> (ProfileSet, Vec<ProfileIssue>, Option<ProfilesFormat>) {
    match loaded {
        Some(loaded) => (loaded.set, loaded.issues, Some(loaded.format)),
        None => (ProfileSet::default(), Vec::new(), None),
    }
}
