//! Moving the configuration as a whole: importing it from the `.savestate`
//! mirror in the backup folder (3.x `handle_import_config_from_backup`) and
//! switching portable mode on or off (3.x `save_settings` with
//! `portable_config_only` changed).
//!
//! Kept from 3.x: the files and their names, the pointer file next to the
//! program (a JSON string with the backup folder), the `portable_config_only`
//! flag left on in the per-user `settings.json`, the files of the old place
//! left there as a copy, and a `.bak-<time>` copy of every file an import
//! replaces.
//!
//! Differences, each with a `differs_from_3x_` test:
//! - every file is read before anything is written: a broken
//!   `settings.json` or profile file in the mirror is refused (3.x copied it
//!   and started from defaults);
//! - the imported settings keep the portable flag of the place they go to
//!   (3.x imported a portable flag into the per-user folder, which then
//!   pointed at a pointer that was not there);
//! - portable mode also moves the profile notes and backup notes (3.x
//!   moved favorites, cloud settings and locks only, so the notes stayed
//!   behind);
//! - the themes of the user (4.0) go along too;
//! - a file already at the destination with other content is kept as
//!   `.bak-<time>` before it is replaced (3.x overwrote it).

use std::fs;
use std::path::{Path, PathBuf};

use jiff::ZonedDateTime;
use serde::Serialize;
use ss_model::{
    LoadedProfiles, LoadedSettings, PROFILES_FILE_NAME, SETTINGS_FILE_NAME, Settings,
    read_profiles, read_settings, write_settings,
};
use ss_store::{
    BACKUP_CONFIG_DIR_NAME, LOCKED_BACKUPS_FILE_NAME, LocationKind, Retry, file_stamp,
    portable_pointer_path, write_atomic,
};

use crate::error::{ConfigRefusal, ServiceError, config_error};
use crate::guard::check;
use crate::library::{BACKUP_NOTES_FILE_NAME, FAVORITES_FILE_NAME, PROFILE_NOTES_FILE_NAME};
use crate::service::AppService;
use crate::themes::{THEMES_DIR_NAME, json_files, read_from_folder};

/// `cloud_settings.json` (owned by `ss-cloud`).
const CLOUD_SETTINGS: &str = ss_cloud::CLOUD_SETTINGS_FILE_NAME;

/// The files 3.x imports from the mirror, besides settings and profiles.
const IMPORTED_EXTRA: [&str; 2] = [FAVORITES_FILE_NAME, CLOUD_SETTINGS];

/// Only a folder that was a portable configuration has these. 3.x never
/// updates them there afterwards, so they fill a gap and never replace a
/// file.
const IMPORTED_IF_MISSING: [&str; 3] = [
    LOCKED_BACKUPS_FILE_NAME,
    PROFILE_NOTES_FILE_NAME,
    BACKUP_NOTES_FILE_NAME,
];

/// The files portable mode moves, besides `settings.json`.
const PORTABLE_FILES: [&str; 6] = [
    PROFILES_FILE_NAME,
    FAVORITES_FILE_NAME,
    CLOUD_SETTINGS,
    LOCKED_BACKUPS_FILE_NAME,
    PROFILE_NOTES_FILE_NAME,
    BACKUP_NOTES_FILE_NAME,
];

/// What to take from the copy in the backup folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Import {
    Everything,
    /// Only the files that are broken here.
    Only {
        settings: bool,
        profiles: bool,
    },
}

impl Import {
    fn wants(self, name: &str) -> bool {
        match self {
            Self::Everything => true,
            Self::Only { settings, profiles } => {
                (settings && name == SETTINGS_FILE_NAME) || (profiles && name == PROFILES_FILE_NAME)
            }
        }
    }
}

/// What an import or a portable switch did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigMoveReport {
    /// Where the files came from and where they went.
    pub from: String,
    pub to: String,
    /// The files written at the destination.
    pub copied: Vec<String>,
    /// Copies kept of the files replaced (`<name>.bak-<time>`).
    pub kept: Vec<String>,
    /// The pointer file written (portable on) or removed (portable off).
    pub pointer: Option<String>,
    /// SaveState must be started again to use the new place (portable).
    pub restart_needed: bool,
}

/// The files taken from a copy in a backup folder, all readable.
struct Mirror {
    settings: Option<LoadedSettings>,
    profiles: Option<LoadedProfiles>,
    extra: Vec<(&'static str, Vec<u8>)>,
}

/// Reads and checks everything before anything is written.
fn read_mirror(
    mirror: &Path,
    which: Import,
    default_backup_dir: &Path,
) -> Result<Mirror, ServiceError> {
    let read = |name: &str| {
        which
            .wants(name)
            .then(|| fs::read(mirror.join(name)).ok())
            .flatten()
    };
    let profiles_text = read(PROFILES_FILE_NAME).map(|b| String::from_utf8_lossy(&b).into_owned());
    let settings_text = read(SETTINGS_FILE_NAME).map(|b| String::from_utf8_lossy(&b).into_owned());
    let extra: Vec<(&'static str, Vec<u8>)> = IMPORTED_EXTRA
        .iter()
        .filter_map(|name| read(name).map(|bytes| (*name, bytes)))
        .collect();
    if profiles_text.is_none() && settings_text.is_none() && extra.is_empty() {
        return Err(config_error(
            ConfigRefusal::NoCopy,
            format!("no configuration file to import in {}", mirror.display()),
        ));
    }
    let broken = |name: &str, error: &dyn std::fmt::Display| {
        config_error(
            ConfigRefusal::BrokenCopy,
            format!("{name} in the mirror cannot be used: {error}"),
        )
    };
    let profiles = profiles_text
        .as_deref()
        .map(|text| read_profiles(text.trim_start_matches('\u{feff}')))
        .transpose()
        .map_err(|e| broken(PROFILES_FILE_NAME, &e))?;
    let settings = settings_text
        .as_deref()
        .map(|text| read_settings(text.trim_start_matches('\u{feff}'), default_backup_dir))
        .transpose()
        .map_err(|e| broken(SETTINGS_FILE_NAME, &e))?;
    for (name, bytes) in &extra {
        if serde_json::from_slice::<serde_json::Value>(trim_bom(bytes)).is_err() {
            return Err(broken(name, &"not valid JSON"));
        }
    }
    Ok(Mirror {
        settings,
        profiles,
        extra,
    })
}

impl AppService {
    /// Imports `settings.json`, `game_save_profiles.json`,
    /// `favorites_status.json` and `cloud_settings.json` from
    /// `<backup folder>/.savestate` into the configuration folder. Missing
    /// files are skipped; each replaced file is kept as `.bak-<time>`. Notes
    /// and locks (a folder that was portable) come too, where there are none.
    ///
    /// # Errors
    /// No mirror folder, the configuration already lives there (portable),
    /// nothing to import, a broken file in the mirror (nothing is written
    /// then), outside the sandbox, or a file cannot be written.
    pub fn import_config_from_mirror(&self) -> Result<ConfigMoveReport, ServiceError> {
        self.import_config(None, Import::Everything)
    }

    /// [`AppService::import_config_from_mirror`] from another backup folder
    /// (`root`), or for some of the files. Settings taken from `root` keep
    /// `root` as backup folder: the file may name the drive letter it had
    /// on another computer.
    pub(crate) fn import_config(
        &self,
        root: Option<&Path>,
        which: Import,
    ) -> Result<ConfigMoveReport, ServiceError> {
        let _job = self.start_job()?;
        let mut store = self.store();
        let config_dir = store.location().dir.clone();
        let mirror = root
            .unwrap_or(&store.settings().backup_base_dir)
            .join(BACKUP_CONFIG_DIR_NAME);
        if !mirror.is_dir() {
            return Err(config_error(
                ConfigRefusal::NoCopy,
                format!("there is no mirror folder {}", mirror.display()),
            ));
        }
        if ss_archive::same_file(&mirror, &config_dir) {
            return Err(config_error(
                ConfigRefusal::AlreadyThere,
                format!(
                    "the configuration already lives in {} (portable mode)",
                    mirror.display()
                ),
            ));
        }
        let default_backup_dir = store.settings().backup_base_dir.clone();
        let Mirror {
            settings,
            profiles,
            extra,
        } = read_mirror(&mirror, which, &default_backup_dir)?;
        self.before_change(&store)?;
        check(self.sandbox(), &default_backup_dir)?;
        if let Some(folder) = root.or(settings
            .as_ref()
            .map(|settings| settings.settings.backup_base_dir.as_path()))
        {
            check(self.sandbox(), folder)?;
        }

        let now = ZonedDateTime::now();
        // The next saves write the mirror in the 4.0 layout: here its 3.x
        // files may be the only good ones.
        store.safety_copy_of(&mirror, &now)?;
        let mut report = ConfigMoveReport {
            from: mirror.display().to_string(),
            to: config_dir.display().to_string(),
            ..ConfigMoveReport::default()
        };
        let present: Vec<&str> = [
            profiles.as_ref().map(|_| PROFILES_FILE_NAME),
            settings.as_ref().map(|_| SETTINGS_FILE_NAME),
        ]
        .into_iter()
        .flatten()
        .chain(extra.iter().map(|(name, _)| *name))
        .collect();
        for name in present {
            if let Some(copy) = keep_copy(&config_dir.join(name), &now)? {
                report.kept.push(copy.display().to_string());
            }
        }
        if let Some(loaded) = settings {
            // The flag says where the configuration lives: it stays the one
            // of this folder.
            let portable = matches!(store.location().kind, LocationKind::Portable { .. });
            store.update_settings(&now, |current| {
                *current = loaded.settings;
                current.portable_config_only = portable;
                if let Some(root) = root {
                    current.backup_base_dir = root.to_path_buf();
                }
            })?;
            report.copied.push(SETTINGS_FILE_NAME.to_owned());
        }
        if let Some(profiles) = profiles {
            store.update_profiles(&now, |set| *set = profiles.set)?;
            report.copied.push(PROFILES_FILE_NAME.to_owned());
        }
        for (name, bytes) in extra {
            write_file(&config_dir.join(name), &bytes)?;
            report.copied.push(name.to_owned());
        }
        if which == Import::Everything {
            for name in IMPORTED_IF_MISSING {
                let target = config_dir.join(name);
                if let Ok(bytes) = fs::read(mirror.join(name))
                    && serde_json::from_slice::<serde_json::Value>(trim_bom(&bytes)).is_ok()
                    && !target.exists()
                {
                    write_file(&target, &bytes)?;
                    report.copied.push(name.to_owned());
                }
            }
            for (name, text) in theme_files(&mirror) {
                let target = config_dir.join(&name);
                if !target.exists() {
                    write_file(&target, text.as_bytes())?;
                    report.copied.push(name);
                }
            }
        }
        tracing::info!(
            "Configuration restored from {}: {}",
            report.from,
            report.copied.join(", ")
        );
        Ok(report)
    }

    /// Whether this configuration can be portable: not the folder of a
    /// `--config-dir`, which would win over the pointer at the next start.
    pub fn portable_available(&self) -> bool {
        !matches!(
            self.store().location().kind,
            LocationKind::Explicit | LocationKind::LegacyPortable
        ) && portable_pointer_path(&self.env).is_some()
            && self.env.app_data_dir.is_some()
    }

    /// The check box in the settings: [`AppService::set_portable`] with the
    /// pointer next to this program and the per-user folder.
    ///
    /// # Errors
    /// Started with `--config-dir`, and see [`AppService::set_portable`].
    pub fn switch_portable(&self, on: bool) -> Result<ConfigMoveReport, ServiceError> {
        if !self.portable_available() {
            return Err(config_error(
                ConfigRefusal::PortableUnavailable,
                "portable mode needs a start without --config-dir".to_owned(),
            ));
        }
        let report = self.set_portable(on, &self.pointer_path()?, &self.per_user_dir()?)?;
        // Until the restart this program works on the new place too: a
        // change made now must not stay behind in the old one.
        self.read_again()?;
        Ok(report)
    }

    /// The backup folder of the settings changed: in portable mode the
    /// configuration lives inside it, so it follows (3.x), with the pointer.
    /// The files in the old folder stay as a copy.
    pub(crate) fn follow_backup_folder(&self) -> Result<(), ServiceError> {
        let (from, to, pointer, settings) = {
            let store = self.store();
            let LocationKind::Portable {
                pointer,
                backup_root,
            } = &store.location().kind
            else {
                return Ok(());
            };
            let settings = store.settings().clone();
            if settings.backup_base_dir == *backup_root {
                return Ok(());
            }
            let to = settings.backup_base_dir.join(BACKUP_CONFIG_DIR_NAME);
            (store.location().dir.clone(), to, pointer.clone(), settings)
        };
        if !ss_archive::same_file(&from, &to) {
            check(self.sandbox(), &to)?;
            let mut report = ConfigMoveReport::default();
            let now = ZonedDateTime::now();
            copy_configuration(&from, &to, &settings, &now, &mut report)?;
        }
        self.write_pointer(&pointer, &settings.backup_base_dir)?;
        tracing::info!("Portable configuration moved to {}", to.display());
        self.read_again()
    }

    /// The configuration is in another folder than when this program
    /// started: it has to start again (see `started_dir`).
    pub fn restart_needed(&self) -> bool {
        self.store().location().dir != self.started_dir
    }

    /// Where the pointer of portable mode goes: next to the program.
    pub(crate) fn pointer_path(&self) -> Result<PathBuf, ServiceError> {
        portable_pointer_path(&self.env).ok_or_else(|| {
            config_error(
                ConfigRefusal::PortableUnavailable,
                "the folder of the program is unknown".to_owned(),
            )
        })
    }

    pub(crate) fn per_user_dir(&self) -> Result<PathBuf, ServiceError> {
        self.env.app_data_dir.clone().ok_or_else(|| {
            config_error(
                ConfigRefusal::Other,
                "the per-user folder is unknown".to_owned(),
            )
        })
    }

    /// The pointer of portable mode: the backup folder as a JSON string,
    /// in a hidden file, both as 3.x.
    pub(crate) fn write_pointer(
        &self,
        pointer: &Path,
        backup_dir: &Path,
    ) -> Result<(), ServiceError> {
        check(self.sandbox(), pointer)?;
        let text = serde_json::to_string(&backup_dir.to_string_lossy())
            .map_err(|e| config_error(ConfigRefusal::Other, e.to_string()))?;
        let io_error = |source| ServiceError::Io {
            path: pointer.to_path_buf(),
            source,
        };
        if let Some(folder) = pointer.parent() {
            fs::create_dir_all(folder).map_err(io_error)?;
        }
        ss_platform::write_hidden(pointer, text.as_bytes()).map_err(io_error)
    }

    /// Switches portable mode. On: the configuration moves to
    /// `<backup folder>/.savestate`, `pointer` (next to the program) names
    /// the backup folder, and the `settings.json` here keeps
    /// `portable_config_only` on (3.x). Off: the configuration moves to
    /// `app_data` (the per-user folder) and `pointer` is removed. The files
    /// of the old place stay as they are. SaveState must be started again.
    ///
    /// # Errors
    /// Already in that mode, no per-user folder, outside the sandbox, or a
    /// file cannot be written.
    pub fn set_portable(
        &self,
        on: bool,
        pointer: &Path,
        app_data: &Path,
    ) -> Result<ConfigMoveReport, ServiceError> {
        let _job = self.start_job()?;
        let mut store = self.store();
        let from = store.location().dir.clone();
        let settings = store.settings().clone();
        let portable_dir = settings.backup_base_dir.join(BACKUP_CONFIG_DIR_NAME);
        // The flag left on in the per-user settings.json also says "on"
        // (3.x): the configuration was moved by this or another SaveState.
        let is_portable = ss_archive::same_file(&from, &portable_dir)
            || matches!(store.location().kind, LocationKind::Portable { .. })
            || (on && settings.portable_config_only);
        if store.location().kind.is_read_only() {
            return Err(config_error(
                ConfigRefusal::PortableUnavailable,
                format!(
                    "{} is a 3.x portable folder without pointer, read only: start SaveState from the folder of its pointer",
                    from.display()
                ),
            ));
        }
        if on == is_portable {
            let state = if on { "on" } else { "off" };
            return Err(config_error(
                ConfigRefusal::AlreadyThere,
                format!("portable mode is already {state}"),
            ));
        }
        let to = if on {
            portable_dir.clone()
        } else {
            app_data.to_path_buf()
        };
        if ss_archive::same_file(&from, &to) {
            return Err(config_error(
                ConfigRefusal::AlreadyThere,
                format!("the configuration is already in {}", to.display()),
            ));
        }
        self.before_change(&store)?;
        check(self.sandbox(), &to)?;
        check(self.sandbox(), pointer)?;
        check(self.sandbox(), &settings.backup_base_dir)?;

        let now = ZonedDateTime::now();
        let mut report = ConfigMoveReport {
            from: from.display().to_string(),
            to: to.display().to_string(),
            restart_needed: true,
            ..ConfigMoveReport::default()
        };
        let mut moved = settings.clone();
        moved.portable_config_only = on;
        let text = copy_configuration(&from, &to, &moved, &now, &mut report)?;

        if on {
            self.write_pointer(pointer, &settings.backup_base_dir)?;
            report.pointer = Some(pointer.display().to_string());
            // The per-user settings.json keeps everything, with the flag on
            // (3.x), so a SaveState started without the pointer says why.
            // Its mirror goes to the new portable folder: the same bytes.
            store.update_settings(&now, |current| current.portable_config_only = true)?;
        } else {
            match fs::remove_file(pointer) {
                Ok(()) => report.pointer = Some(pointer.display().to_string()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(ServiceError::Io {
                        path: pointer.to_path_buf(),
                        source,
                    });
                }
            }
            // The portable folder is the mirror again: its settings say
            // "not portable", so it is never taken for the configuration.
            write_file(&from.join(SETTINGS_FILE_NAME), text.as_bytes())?;
        }
        tracing::info!("Portable mode {on}: {} to {}", report.from, report.to);
        Ok(report)
    }
}

/// Copies the files of portable mode from `from` to `to`, with `settings`
/// as `settings.json` (returned as text). Other files already there are
/// kept as `.bak-<time>`.
fn copy_configuration(
    from: &Path,
    to: &Path,
    settings: &Settings,
    now: &ZonedDateTime,
    report: &mut ConfigMoveReport,
) -> Result<String, ServiceError> {
    fs::create_dir_all(to).map_err(|source| ServiceError::Io {
        path: to.to_path_buf(),
        source,
    })?;
    let text =
        write_settings(settings).map_err(|e| config_error(ConfigRefusal::Other, e.to_string()))?;
    let mut copy = |name: &str, bytes: &[u8]| -> Result<(), ServiceError> {
        let target = to.join(name);
        if let Some(kept) = keep_copy_if_different(&target, bytes, now)? {
            report.kept.push(kept.display().to_string());
        }
        write_file(&target, bytes)?;
        report.copied.push(name.to_owned());
        Ok(())
    };
    for name in PORTABLE_FILES {
        if let Ok(bytes) = fs::read(from.join(name)) {
            copy(name, &bytes)?;
        }
    }
    let themes = theme_files(from);
    for (name, text) in &themes {
        copy(name, text.as_bytes())?;
    }
    copy(SETTINGS_FILE_NAME, text.as_bytes())?;
    // A theme deleted since the last move must not come back.
    for path in json_files(&to.join(THEMES_DIR_NAME)) {
        let name = theme_name(&path);
        if !themes.iter().any(|(kept, _)| *kept == name)
            && let Some(copy) = keep_copy(&path, now)?
        {
            let _ = fs::remove_file(&path);
            report.kept.push(copy.display().to_string());
        }
    }
    Ok(text)
}

/// The themes of the user in a configuration folder, `themes/<id>.json`,
/// and their text. What is no theme file stays where it is.
fn theme_files(folder: &Path) -> Vec<(String, String)> {
    json_files(&folder.join(THEMES_DIR_NAME))
        .into_iter()
        .filter_map(|path| Some((theme_name(&path), read_from_folder(&path).ok()?)))
        .collect()
}

fn theme_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("{THEMES_DIR_NAME}/{name}")
}

fn trim_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), ServiceError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| ServiceError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    write_atomic(path, bytes, Retry::DEFAULT).map_err(|source| ServiceError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Copies `path` to `<path>.bak-<time>` when it exists (3.x import).
pub(crate) fn keep_copy(path: &Path, now: &ZonedDateTime) -> Result<Option<PathBuf>, ServiceError> {
    let Ok(bytes) = fs::read(path) else {
        return Ok(None);
    };
    let stamp = file_stamp(now);
    let mut number = 1;
    loop {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".bak-{stamp}"));
        if number > 1 {
            name.push(format!("-{number}"));
        }
        let copy = PathBuf::from(name);
        // Two copies in the same second: the first one is never replaced.
        match fs::read(&copy) {
            Ok(there) if there == bytes => return Ok(Some(copy)),
            Ok(_) => number += 1,
            Err(_) => {
                write_file(&copy, &bytes)?;
                return Ok(Some(copy));
            }
        }
    }
}

/// Copies of the configuration in `<backup_dir>/.savestate` that the user
/// did not want to use: the next saves of this one would replace it, and it
/// may be the only one with those profiles.
pub(crate) fn keep_refused_configuration(backup_dir: &Path) -> Result<(), ServiceError> {
    let folder = backup_dir.join(BACKUP_CONFIG_DIR_NAME);
    let now = ZonedDateTime::now();
    for name in [SETTINGS_FILE_NAME, PROFILES_FILE_NAME] {
        if let Some(copy) = keep_copy(&folder.join(name), &now)? {
            tracing::info!("Not used, a copy was kept: {}", copy.display());
        }
    }
    Ok(())
}

/// [`keep_copy`] only when the file holds something else than `bytes`.
fn keep_copy_if_different(
    path: &Path,
    bytes: &[u8],
    now: &ZonedDateTime,
) -> Result<Option<PathBuf>, ServiceError> {
    match fs::read(path) {
        Ok(old) if old != bytes => keep_copy(path, now),
        _ => Ok(None),
    }
}
