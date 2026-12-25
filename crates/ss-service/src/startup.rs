//! The questions before the first screen (3.x `main.py`, the first launch
//! of `SettingsDialog`, `backup_dir_validator.py`):
//!
//! 1. portable mode is set up but its settings file is not there;
//! 2. a portable configuration was found without its pointer;
//! 3. first launch: the settings, or the configuration kept in the backup
//!    folder;
//! 4. the 3.x files could not be copied (`crate::safety`): SaveState does
//!    not go on;
//! 5. a configuration file that cannot be used;
//! 6. the backup folder is gone;
//! 7. where the copy of the 3.x files is (once), and that 3.x is open.
//!
//! [`AppService::startup`] only looks, except for the copy of the 3.x
//! files; each answer has its own call, and the page asks again after it
//! until nothing is left to ask. Nothing else is written before an answer.
//!
//! Differences from 3.x, each with a `differs_from_3x_` test:
//! - a missing backup folder is never made silently: on a drive that is not
//!   plugged in 3.x made an empty folder and showed no backups;
//! - other drives are searched for the whole path, not only for a folder in
//!   the root;
//! - broken files are told (3.x started as if they were empty);
//! - a portable configuration without its pointer can be used again (3.x
//!   kept writing there, or opened the old per-user files).

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ss_model::{
    PROFILES_FILE_NAME, ProfileIssue, SETTINGS_FILE_NAME, read_profiles, read_settings,
};
use ss_store::{
    BACKUP_CONFIG_DIR_NAME, ConfigLocation, ConfigStore, FileStatus, LocationKind, LocationNote,
    portable_pointer_path,
};

use crate::config_files::{ConfigMoveReport, Import, keep_copy, keep_refused_configuration};
use crate::edit::{LANGUAGE_CHOICES, SettingsEdit};
use crate::error::{ConfigRefusal, ServiceError, config_error};
use crate::guard::check;
use crate::service::AppService;

/// `settings.json`: the chosen language.
const LANGUAGE: &str = "language";

/// What the page has to ask now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StartupQuestion {
    /// Portable mode: this settings file is missing (is the drive ready?).
    SettingsMissing { file: String },
    /// A portable configuration without the pointer next to the program,
    /// for example after unpacking SaveState into a new folder.
    /// `per_user`: there is also a per-user configuration to go on with.
    PortableFound { folder: String, per_user: bool },
    /// The settings of the first launch (the page also reads
    /// [`AppService::settings_for_edit`]).
    FirstLaunch,
    /// Files that cannot be used.
    Problems {
        problems: Vec<ConfigProblem>,
        /// The copy in the backup folder can replace the broken files.
        can_restore: bool,
    },
    /// The backup folder does not exist. `elsewhere`: the same path on
    /// other drives.
    BackupFolderMissing {
        folder: String,
        elsewhere: Vec<String>,
    },
    /// The files of 3.x in `folder` could not be copied: only "Retry" and
    /// "Quit".
    SafetyCopyFailed {
        folder: String,
        /// English.
        detail: String,
    },
    /// This configuration comes from 3.x. `copy`: where its copy is, `None`
    /// when that was told already. `running`: 3.x is open now.
    From3x { copy: Option<String>, running: bool },
}

/// One thing wrong in the configuration, without words: the page has them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigProblem {
    /// The file it is about.
    pub file: String,
    /// `broken` (a copy was kept in `copy`, defaults are used),
    /// `brokenNotCopied`, `unreadable`, `tooNew` (kept as it is, nothing is
    /// saved there), `profilesUnreadable` and `valuesIgnored` (`items`),
    /// `pointerUnreadable`.
    pub code: &'static str,
    pub copy: Option<String>,
    /// English.
    pub detail: String,
    pub items: Vec<String>,
    /// SaveState cannot save, or lost sight of something: always told. The
    /// others are told once.
    pub serious: bool,
}

/// The state of the start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupView {
    pub question: Option<StartupQuestion>,
    /// Small problems, told once while everything works.
    pub notes: Vec<ConfigProblem>,
    /// The configuration is now in another folder: SaveState has to start
    /// again before anything else.
    pub restart_needed: bool,
}

/// What the user saves at the first launch.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstSetup {
    pub settings: SettingsEdit,
    /// `None` = as it is.
    #[serde(default)]
    pub language: Option<String>,
    pub portable: bool,
    /// Take the configuration found in the backup folder instead.
    #[serde(default)]
    pub restore: bool,
}

impl AppService {
    /// What to ask before the window can be used. `problems_seen`: the user
    /// chose to go on with the broken files.
    pub fn startup(&self, problems_seen: bool) -> StartupView {
        let store = self.store();
        let moved = store.location().dir != self.started_dir;
        let (serious, notes): (Vec<_>, Vec<_>) = config_problems(&store)
            .into_iter()
            .partition(|problem| problem.serious);
        let setting_up = self.setting_up.load(Ordering::SeqCst);
        let backup_dir = store.settings().backup_base_dir.clone();
        let asked = if setting_up || store.is_first_launch() {
            Err(Box::new(StartupQuestion::FirstLaunch))
        } else if let Some(question) = portable_question(&store, self.has_per_user_settings()) {
            Err(Box::new(question))
        } else {
            self.startup_copy(&store)
        };
        let question = match asked {
            Err(question) => Some(*question),
            Ok(_) if !serious.is_empty() && !problems_seen => Some(StartupQuestion::Problems {
                can_restore: can_restore(&store),
                problems: serious,
            }),
            Ok(copy) => {
                let kind = store.location().kind.clone();
                drop(store);
                // Looking for a folder on a slow drive must not block the rest.
                (!backup_dir.is_dir())
                    .then(|| StartupQuestion::BackupFolderMissing {
                        elsewhere: find_elsewhere(&backup_dir, &self.drives())
                            .into_iter()
                            .map(|folder| folder.display().to_string())
                            .collect(),
                        folder: backup_dir.display().to_string(),
                    })
                    .or_else(|| self.question_from_3x(copy.as_ref(), &kind))
            }
        };
        StartupView {
            restart_needed: moved && question.is_none(),
            question,
            notes,
        }
    }

    /// Looks for the configuration again ("Retry").
    ///
    /// # Errors
    /// No configuration folder, or outside the sandbox.
    pub fn read_again(&self) -> Result<(), ServiceError> {
        self.use_location(ConfigLocation::resolve(&self.env)?)
    }

    /// "Set Up Again": the first launch follows, in the per-user folder.
    /// Nothing is written until it is saved, so quitting changes nothing.
    ///
    /// # Errors
    /// No per-user folder, or outside the sandbox.
    pub fn set_up_again(&self) -> Result<(), ServiceError> {
        let dir = self.per_user_dir()?;
        self.use_location(ConfigLocation {
            dir,
            kind: LocationKind::AppData,
            notes: Vec::new(),
        })?;
        self.setting_up.store(true, Ordering::SeqCst);
        tracing::info!("The configuration is set up again");
        Ok(())
    }

    /// Uses the portable configuration that has no pointer: writes the
    /// pointer next to the program.
    ///
    /// # Errors
    /// None was found, outside the sandbox, or the pointer cannot be
    /// written.
    pub fn use_portable_found(&self) -> Result<(), ServiceError> {
        let Some(StartupQuestion::PortableFound { folder, .. }) =
            portable_question(&self.store(), true)
        else {
            return Err(config_error(
                ConfigRefusal::NoCopy,
                "no portable configuration without pointer was found".to_owned(),
            ));
        };
        let root = Path::new(&folder).parent().unwrap_or(Path::new(&folder));
        self.write_pointer(&self.pointer_path()?, root)?;
        tracing::info!("Portable configuration {folder} is used again");
        self.read_again()
    }

    /// Goes on with the per-user configuration instead: its portable flag
    /// is turned off. Without one the first launch follows. The portable
    /// files stay, also as copies.
    ///
    /// # Errors
    /// Outside the sandbox, or `settings.json` cannot be saved.
    pub fn refuse_portable_found(&self) -> Result<(), ServiceError> {
        if !self.has_per_user_settings() {
            return self.set_up_again();
        }
        self.use_location(ConfigLocation {
            dir: self.per_user_dir()?,
            kind: LocationKind::AppData,
            notes: Vec::new(),
        })?;
        self.keep_refused()?;
        self.change_settings(|settings| settings.portable_config_only = false)?;
        self.read_again()
    }

    /// Whether this backup folder holds a configuration that can be taken:
    /// both files, readable (3.x "Existing configuration found!").
    pub fn has_configuration(&self, backup_dir: &str) -> bool {
        let folder = Path::new(backup_dir.trim());
        folder.is_absolute() && good_copy(folder) == (true, true)
    }

    /// Saves the first launch. The result says what was restored.
    ///
    /// # Errors
    /// The checks of [`AppService::update_settings`], a broken copy, or a
    /// file cannot be written.
    pub fn first_setup(
        &self,
        setup: &FirstSetup,
    ) -> Result<Option<ConfigMoveReport>, ServiceError> {
        if let Some(code) = &setup.language
            && !LANGUAGE_CHOICES.contains(&code.as_str())
        {
            return Err(ServiceError::InvalidValue("language"));
        }
        let report = if setup.restore {
            let folder = PathBuf::from(setup.settings.backup_base_dir.trim());
            Some(self.import_config(Some(&folder), Import::Everything)?)
        } else {
            let folder = PathBuf::from(setup.settings.backup_base_dir.trim());
            // Anything else is refused just below, with its own error.
            if folder.is_absolute() {
                check(self.sandbox(), &folder)?;
                keep_refused_configuration(&folder)?;
            }
            self.update_settings(&setup.settings)?;
            None
        };
        // After an import the language of the file wins.
        self.change_settings(|settings| {
            settings.portable_config_only = false;
            if let Some(code) = setup.language.as_ref().filter(|_| !setup.restore) {
                settings
                    .extra
                    .insert(LANGUAGE.to_owned(), Value::String(code.clone()));
            }
        })?;
        self.forget_pointer()?;
        self.setting_up.store(false, Ordering::SeqCst);
        if setup.portable && !setup.restore {
            self.switch_portable(true)?;
        }
        // What was imported counts as read from now on.
        self.read_again()?;
        tracing::info!(
            "First launch done (restored: {}, portable: {})",
            setup.restore,
            setup.portable && !setup.restore
        );
        Ok(report)
    }

    /// "Use default settings and continue?": saves them, and makes the
    /// default backup folder (the user just agreed to it).
    ///
    /// # Errors
    /// Outside the sandbox, or a file or the folder cannot be written.
    pub fn use_defaults(&self) -> Result<(), ServiceError> {
        let folder = self.store().settings().backup_base_dir.clone();
        self.make_folder(&folder)?;
        self.keep_refused()?;
        self.change_settings(|settings| settings.portable_config_only = false)?;
        self.forget_pointer()?;
        self.setting_up.store(false, Ordering::SeqCst);
        tracing::info!("First launch: the default settings are used");
        self.read_again()
    }

    /// Replaces the broken files with the copies in `backup_dir` (default:
    /// the backup folder of the settings). Good files are not touched.
    ///
    /// # Errors
    /// See [`AppService::import_config_from_mirror`].
    pub fn restore_broken(
        &self,
        backup_dir: Option<&Path>,
    ) -> Result<ConfigMoveReport, ServiceError> {
        let which = {
            let store = self.store();
            Import::Only {
                settings: *store.settings_status() != FileStatus::Read,
                profiles: *store.profiles_status() != FileStatus::Read,
            }
        };
        let report = self.import_config(backup_dir, which)?;
        self.read_again()?;
        Ok(report)
    }

    /// The backup folder is gone: uses this one from now on, or makes it
    /// again (`create`).
    ///
    /// # Errors
    /// The folder does not exist (and `create` is off), cannot be made, is
    /// outside the sandbox, or `settings.json` cannot be saved.
    pub fn choose_backup_folder(&self, folder: &Path, create: bool) -> Result<(), ServiceError> {
        if !folder.is_absolute() {
            return Err(ServiceError::PathNotFound(folder.to_path_buf()));
        }
        check(self.sandbox(), folder)?;
        if create {
            self.make_folder(folder)?;
        } else if !folder.is_dir() {
            return Err(ServiceError::PathNotFound(folder.to_path_buf()));
        }
        if self.store().settings().backup_base_dir != folder {
            self.change_settings(|settings| settings.backup_base_dir = folder.to_path_buf())?;
            self.follow_backup_folder()?;
        }
        tracing::info!("Backup folder: {} (made: {create})", folder.display());
        Ok(())
    }

    /// See [`keep_refused_configuration`], for the backup folder in use.
    fn keep_refused(&self) -> Result<(), ServiceError> {
        let folder = self.store().settings().backup_base_dir.clone();
        check(self.sandbox(), &folder)?;
        keep_refused_configuration(&folder)
    }

    fn make_folder(&self, folder: &Path) -> Result<(), ServiceError> {
        check(self.sandbox(), folder)?;
        fs::create_dir_all(folder).map_err(|source| ServiceError::Io {
            path: folder.to_path_buf(),
            source,
        })
    }

    /// Changes the settings just read from the file.
    fn change_settings(
        &self,
        change: impl FnOnce(&mut ss_model::Settings),
    ) -> Result<(), ServiceError> {
        let mut store = self.store();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), change)?;
        Ok(())
    }

    /// The configuration is in the per-user folder now: a pointer left next
    /// to the program would win at the next start. A copy is kept.
    fn forget_pointer(&self) -> Result<(), ServiceError> {
        let Some(pointer) = portable_pointer_path(&self.env).filter(|path| path.is_file()) else {
            return Ok(());
        };
        if self.store().location().kind == LocationKind::Explicit {
            return Ok(());
        }
        check(self.sandbox(), &pointer)?;
        keep_copy(&pointer, &ZonedDateTime::now())?;
        fs::remove_file(&pointer).map_err(|source| ServiceError::Io {
            path: pointer,
            source,
        })
    }

    fn has_per_user_settings(&self) -> bool {
        self.env
            .app_data_dir
            .as_ref()
            .is_some_and(|dir| dir.join(SETTINGS_FILE_NAME).is_file())
    }

    /// The roots where a backup folder may have gone: the drives of the
    /// computer, or the folders in `<sandbox>/drives`.
    fn drives(&self) -> Vec<PathBuf> {
        match self.sandbox() {
            Some(sandbox) => folders_in(&crate::computer::plain(sandbox.root()).join("drives")),
            None => system_drives(),
        }
    }
}

fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()
    });
    found.sort();
    found
}

#[cfg(windows)]
fn system_drives() -> Vec<PathBuf> {
    // A: and B: are floppy drives: looking there makes noise and waits.
    ('C'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        .filter(|root| root.is_dir())
        .collect()
}

#[cfg(not(windows))]
fn system_drives() -> Vec<PathBuf> {
    let user = std::env::var("USER").unwrap_or_default();
    let mut found = folders_in(Path::new("/mnt"));
    for parent in ["/media", "/run/media"] {
        if !user.is_empty() {
            found.extend(folders_in(&Path::new(parent).join(&user)));
        }
    }
    found
}

/// The path of `folder` below its drive, looked for on the other drives.
fn find_elsewhere(folder: &Path, drives: &[PathBuf]) -> Vec<PathBuf> {
    let own = drives
        .iter()
        .filter(|drive| folder.starts_with(drive))
        .max_by_key(|drive| drive.components().count());
    let below: PathBuf = match own {
        Some(drive) => folder.strip_prefix(drive).unwrap_or(folder).to_path_buf(),
        // Its drive is not there at all: on Windows the letter is the
        // drive; elsewhere (and in a sandbox) the name of the folder next
        // to the known ones is.
        None => match drives.first().and_then(|drive| drive.parent()) {
            Some(parent) if folder.starts_with(parent) => folder
                .strip_prefix(parent)
                .unwrap_or(folder)
                .components()
                .skip(1)
                .collect(),
            _ => folder
                .components()
                .filter(|part| !matches!(part, Component::Prefix(_) | Component::RootDir))
                .collect(),
        },
    };
    if below.as_os_str().is_empty() {
        return Vec::new();
    }
    drives
        .iter()
        .map(|drive| drive.join(&below))
        .filter(|candidate| candidate != folder && candidate.is_dir())
        .collect()
}

/// Which files of the copy in `<backup_dir>/.savestate` can be read:
/// settings, profiles.
fn good_copy(backup_dir: &Path) -> (bool, bool) {
    let read = |name: &str| {
        fs::read_to_string(backup_dir.join(BACKUP_CONFIG_DIR_NAME).join(name))
            .ok()
            .map(|text| text.trim_start_matches('\u{feff}').to_owned())
    };
    (
        read(SETTINGS_FILE_NAME).is_some_and(|text| read_settings(&text, Path::new("")).is_ok()),
        read(PROFILES_FILE_NAME).is_some_and(|text| read_profiles(&text).is_ok()),
    )
}

/// The backup folder of the settings has a good copy of each broken file
/// that a restore may replace.
fn can_restore(store: &ConfigStore) -> bool {
    if matches!(store.location().kind, LocationKind::Portable { .. }) {
        return false;
    }
    let (settings, profiles) = good_copy(&store.settings().backup_base_dir);
    let fixable = |status: &FileStatus, good: bool| match status {
        FileStatus::Corrupt { copy: Some(_), .. } => good,
        FileStatus::Read | FileStatus::Missing => true,
        _ => false,
    };
    fixable(store.settings_status(), settings) && fixable(store.profiles_status(), profiles)
}

fn portable_question(store: &ConfigStore, per_user: bool) -> Option<StartupQuestion> {
    let location = store.location();
    match &location.kind {
        LocationKind::Portable { .. } if *store.settings_status() == FileStatus::Missing => {
            Some(StartupQuestion::SettingsMissing {
                file: location.dir.join(SETTINGS_FILE_NAME).display().to_string(),
            })
        }
        LocationKind::LegacyPortable => Some(StartupQuestion::PortableFound {
            folder: location.dir.display().to_string(),
            per_user,
        }),
        LocationKind::AppData if store.settings().portable_config_only => {
            // The settings here say where the configuration went.
            let folder = store
                .settings()
                .backup_base_dir
                .join(BACKUP_CONFIG_DIR_NAME);
            let text = fs::read_to_string(folder.join(SETTINGS_FILE_NAME)).ok()?;
            let there = read_settings(text.trim_start_matches('\u{feff}'), Path::new("")).ok()?;
            there
                .settings
                .portable_config_only
                .then(|| StartupQuestion::PortableFound {
                    folder: folder.display().to_string(),
                    per_user,
                })
        }
        _ => None,
    }
}

fn config_problems(store: &ConfigStore) -> Vec<ConfigProblem> {
    let dir = &store.location().dir;
    let mut problems = Vec::new();
    for (name, status) in [
        (SETTINGS_FILE_NAME, store.settings_status()),
        (PROFILES_FILE_NAME, store.profiles_status()),
    ] {
        let (code, copy, detail) = match status {
            FileStatus::Read | FileStatus::Missing => continue,
            FileStatus::Corrupt { detail, copy } => (
                if copy.is_some() {
                    "broken"
                } else {
                    "brokenNotCopied"
                },
                copy.as_ref().map(|copy| copy.display().to_string()),
                detail.clone(),
            ),
            FileStatus::TooNew { version } => ("tooNew", None, format!("version {version}")),
            FileStatus::Unreadable { detail } => ("unreadable", None, detail.clone()),
        };
        problems.push(ConfigProblem {
            file: dir.join(name).display().to_string(),
            code,
            copy,
            detail,
            items: Vec::new(),
            serious: true,
        });
    }
    let note = |file: PathBuf, code, items: Vec<String>| ConfigProblem {
        file: file.display().to_string(),
        code,
        copy: None,
        detail: String::new(),
        items,
        serious: false,
    };
    let unreadable: Vec<String> = store
        .profile_issues()
        .iter()
        .filter_map(|issue| match issue {
            ProfileIssue::Unreadable { profile, .. } => Some(profile.clone()),
            _ => None,
        })
        .collect();
    if !unreadable.is_empty() {
        problems.push(note(
            dir.join(PROFILES_FILE_NAME),
            "profilesUnreadable",
            unreadable,
        ));
    }
    let ignored: Vec<String> = store
        .invalid_settings()
        .iter()
        .map(|invalid| invalid.field.to_owned())
        .collect();
    if !ignored.is_empty() {
        problems.push(note(dir.join(SETTINGS_FILE_NAME), "valuesIgnored", ignored));
    }
    for found in &store.location().notes {
        if let LocationNote::PointerUnreadable { pointer } = found {
            problems.push(note(pointer.clone(), "pointerUnreadable", Vec::new()));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differs_from_3x_the_whole_path_is_looked_for_on_the_other_drives() {
        // 3.x looked only for a folder in the root of a drive.
        let dir = tempfile::tempdir().expect("temp");
        for folder in ["E", "F/Games/Backups", "G/Backups"] {
            fs::create_dir_all(dir.path().join(folder)).expect("mkdir");
        }
        let drives = folders_in(dir.path());
        let found = [dir.path().join("F/Games/Backups")];
        // The drive is there without the folder, or not there at all.
        for gone in ["E/Games/Backups", "X/Games/Backups"] {
            assert_eq!(find_elsewhere(&dir.path().join(gone), &drives), found);
        }
        assert_eq!(find_elsewhere(&dir.path().join("E"), &drives).len(), 0);
        assert_eq!(find_elsewhere(&dir.path().join("E/x"), &[]).len(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_letter_is_a_drive() {
        let dir = tempfile::tempdir().expect("temp");
        fs::create_dir(dir.path().join("Backups")).expect("mkdir");
        let drives = [dir.path().to_path_buf()];
        assert_eq!(
            find_elsewhere(Path::new(r"Q:\Backups"), &drives),
            [dir.path().join("Backups")]
        );
    }
}
