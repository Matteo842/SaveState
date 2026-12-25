//! Where the configuration lives. [`ConfigLocation::resolve`] is the only
//! place that decides it (`02-architettura-rust.md` §3.3). It only reads
//! files: it creates nothing, so it is safe to call at any time.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use ss_model::{SETTINGS_FILE_NAME, read_settings};

use crate::env::Env;

/// Pointer file next to the program; it names the backup folder that holds
/// the portable configuration (same file as 3.x).
pub const PORTABLE_POINTER_FILE_NAME: &str = ".savestate_portable.json";

/// Folder inside the backup folder that holds the portable configuration,
/// or the mirror when the configuration is in `AppData`.
pub const BACKUP_CONFIG_DIR_NAME: &str = ".savestate";

/// The folder of `settings.json` and `game_save_profiles.json`, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLocation {
    pub dir: PathBuf,
    pub kind: LocationKind,
    /// Things worth showing in `doctor` and in the log. None of them stops
    /// SaveState.
    pub notes: Vec<LocationNote>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationKind {
    /// Given with `--config-dir`.
    Explicit,
    /// Pointer file next to the program: `<backup_root>/.savestate`.
    Portable {
        pointer: PathBuf,
        backup_root: PathBuf,
    },
    /// `<default backup folder>/.savestate` holding portable settings, but no
    /// usable pointer. 3.x reads and writes it as a last resort; 4.0 only
    /// reads it, so the configuration can be moved to a normal place.
    LegacyPortable,
    /// Per-user data folder.
    AppData,
}

impl LocationKind {
    /// Saving is refused in a read-only location.
    pub fn is_read_only(&self) -> bool {
        matches!(self, Self::LegacyPortable)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocationNote {
    /// The pointer file exists but names no folder: it is ignored.
    PointerUnreadable { pointer: PathBuf },
    /// The pointer was used although `settings.json` in `AppData` says
    /// portable mode is off. 3.x would use `AppData` here.
    PointerOverridesAppData { app_data_settings: PathBuf },
    /// `settings.json` in `AppData` says portable mode is on, but there is no
    /// usable pointer next to the program (for example 4.0 was unpacked in a
    /// new folder). `AppData` is used, as in 3.x.
    PortableFlagWithoutPointer { pointer: PathBuf },
    /// `settings.json` in `AppData` cannot be read: its portable flag is unknown.
    AppDataSettingsUnreadable { path: PathBuf },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LocationError {
    #[error(
        "no folder for the configuration: no --config-dir, no portable pointer and no per-user data folder"
    )]
    NoConfigDir,
}

/// Portable flag of a `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PortableFlag {
    NoFile,
    Unreadable,
    Off,
    On,
}

/// Content of the pointer file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pointer {
    NoFile,
    Unreadable,
    BackupRoot(PathBuf),
}

impl ConfigLocation {
    /// Decides the configuration folder. The cases, in order:
    ///
    /// 1. `--config-dir`.
    /// 2. Pointer file next to the program (next to the `.AppImage` file on
    ///    Linux) → `<backup folder>/.savestate`.
    /// 3. No usable pointer, `AppData` settings missing or saying "portable",
    ///    and `<default backup folder>/.savestate/settings.json` saying
    ///    "portable" → that folder, read-only ([`LocationKind::LegacyPortable`]).
    /// 4. `AppData`.
    ///
    /// # Errors
    /// [`LocationError::NoConfigDir`] when no case applies and the per-user
    /// data folder is unknown (for example `LOCALAPPDATA` is not set).
    pub fn resolve(env: &Env) -> Result<Self, LocationError> {
        if let Some(dir) = &env.config_dir_arg {
            return Ok(Self {
                dir: dir.clone(),
                kind: LocationKind::Explicit,
                notes: Vec::new(),
            });
        }

        let mut notes = Vec::new();
        let app_data_settings = env
            .app_data_dir
            .as_ref()
            .map(|dir| dir.join(SETTINGS_FILE_NAME));
        let app_data_flag = app_data_settings
            .as_deref()
            .map_or(PortableFlag::NoFile, read_portable_flag);

        let pointer_path = pointer_path(env);
        match pointer_path
            .as_deref()
            .map_or(Pointer::NoFile, read_pointer)
        {
            Pointer::BackupRoot(backup_root) => {
                if app_data_flag == PortableFlag::Off
                    && let Some(path) = app_data_settings
                {
                    notes.push(LocationNote::PointerOverridesAppData {
                        app_data_settings: path,
                    });
                }
                return Ok(Self {
                    dir: backup_root.join(BACKUP_CONFIG_DIR_NAME),
                    kind: LocationKind::Portable {
                        pointer: pointer_path.unwrap_or_default(),
                        backup_root,
                    },
                    notes,
                });
            }
            Pointer::Unreadable => notes.push(LocationNote::PointerUnreadable {
                pointer: pointer_path.clone().unwrap_or_default(),
            }),
            Pointer::NoFile => {}
        }

        if app_data_flag == PortableFlag::Unreadable
            && let Some(path) = &app_data_settings
        {
            notes.push(LocationNote::AppDataSettingsUnreadable { path: path.clone() });
        }
        if app_data_flag == PortableFlag::On {
            notes.push(LocationNote::PortableFlagWithoutPointer {
                pointer: pointer_path.unwrap_or_default(),
            });
        }

        // 3.x looks here when it wants a portable configuration and has no
        // pointer. It also looks when AppData says "not portable"; 4.0 does not.
        if app_data_flag != PortableFlag::Off {
            let legacy = env.default_backup_dir.join(BACKUP_CONFIG_DIR_NAME);
            if read_portable_flag(&legacy.join(SETTINGS_FILE_NAME)) == PortableFlag::On {
                return Ok(Self {
                    dir: legacy,
                    kind: LocationKind::LegacyPortable,
                    notes,
                });
            }
        }

        let dir = env.app_data_dir.clone().ok_or(LocationError::NoConfigDir)?;
        Ok(Self {
            dir,
            kind: LocationKind::AppData,
            notes,
        })
    }
}

/// `.savestate_portable.json` next to the `.AppImage` file when `APPIMAGE`
/// names an existing file, otherwise next to the program (as 3.x). Used by
/// the switch of portable mode, which writes or removes it.
pub fn portable_pointer_path(env: &Env) -> Option<PathBuf> {
    pointer_path(env)
}

fn pointer_path(env: &Env) -> Option<PathBuf> {
    let folder = match &env.appimage {
        Some(appimage) if appimage.is_file() => appimage.parent().map(Path::to_path_buf),
        _ => env.exe_dir.clone(),
    };
    folder.map(|folder| folder.join(PORTABLE_POINTER_FILE_NAME))
}

/// 3.x accepts a JSON string, or an object with `backup_base_dir` or `path`
/// (the first non-empty string wins). A relative path is taken relative to
/// the pointer's folder; 3.x takes it relative to the current folder, which
/// depends on how the program was started.
fn read_pointer(path: &Path) -> Pointer {
    if !path.is_file() {
        return Pointer::NoFile;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return Pointer::Unreadable;
    };
    let Ok(value) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return Pointer::Unreadable;
    };
    let named = match &value {
        Value::String(text) => Some(text.as_str()),
        Value::Object(object) => ["backup_base_dir", "path"].iter().find_map(|key| {
            object
                .get(*key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
        }),
        _ => None,
    };
    match named.filter(|text| !text.is_empty()) {
        Some(text) => {
            let root = PathBuf::from(text);
            let root = match path.parent() {
                Some(folder) if root.is_relative() => folder.join(root),
                _ => root,
            };
            Pointer::BackupRoot(root)
        }
        None => Pointer::Unreadable,
    }
}

/// `portable_config_only` of a `settings.json`, with the 3.x truth rules.
fn read_portable_flag(path: &Path) -> PortableFlag {
    if !path.is_file() {
        return PortableFlag::NoFile;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return PortableFlag::Unreadable;
    };
    // The backup folder does not matter here: only the flag is used.
    match read_settings(text.trim_start_matches('\u{feff}'), Path::new("")) {
        Ok(loaded) if loaded.settings.portable_config_only => PortableFlag::On,
        Ok(_) => PortableFlag::Off,
        Err(_) => PortableFlag::Unreadable,
    }
}
