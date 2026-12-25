//! Global settings (`settings.json`). Only the fields the backup core needs are
//! typed here; every other field (theme, language, controller, ...) is kept
//! unchanged in [`Settings::extra`] until the phase that needs it types it.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::ModelError;
use crate::json::{python_int, strict_int, to_pretty_json, truthy, unknown_fields};

/// File name of the global settings, same as 3.x.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// `schema_version` written by 4.0. 3.x files have no such field (= version 1).
pub const SETTINGS_SCHEMA_VERSION: i64 = 2;

/// Default number of backups kept per profile (`config.MAX_BACKUPS` in 3.x).
pub const DEFAULT_MAX_BACKUPS: u32 = 3;

/// Default source size limit in MB (`load_settings` defaults in 3.x).
pub const DEFAULT_MAX_SOURCE_SIZE_MB: u64 = 200;

/// Zip compression of a backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressionMode {
    /// Deflate level 6.
    Standard,
    /// Deflate level 9.
    Maximum,
    /// Deflate level 1. Legacy value, no longer offered by the 3.x interface.
    Fast,
    /// No compression.
    Stored,
}

impl CompressionMode {
    /// Reads the names written by 3.x, including the old aliases
    /// `best` (= maximum) and `none` (= stored).
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "standard" => Some(Self::Standard),
            "maximum" | "best" => Some(Self::Maximum),
            "fast" => Some(Self::Fast),
            "stored" | "none" => Some(Self::Stored),
            _ => None,
        }
    }

    /// The name written to JSON files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Maximum => "maximum",
            Self::Fast => "fast",
            Self::Stored => "stored",
        }
    }

    /// Deflate level, or `None` for stored (no compression).
    pub fn deflate_level(self) -> Option<u32> {
        match self {
            Self::Standard => Some(6),
            Self::Maximum => Some(9),
            Self::Fast => Some(1),
            Self::Stored => None,
        }
    }
}

/// Largest total size of a profile's saves that may be backed up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SizeLimit {
    /// `-1` in 3.x files.
    Unlimited,
    /// At least 1 MB.
    Megabytes(u64),
}

impl SizeLimit {
    /// Reads the 3.x number: `-1` = no limit, `1` or more = MB. Anything else is invalid.
    pub fn from_3x(value: i64) -> Option<Self> {
        match value {
            -1 => Some(Self::Unlimited),
            1.. => u64::try_from(value).ok().map(Self::Megabytes),
            _ => None,
        }
    }

    /// The number written to JSON files.
    pub fn to_3x(self) -> i64 {
        match self {
            Self::Unlimited => -1,
            Self::Megabytes(mb) => i64::try_from(mb).unwrap_or(i64::MAX),
        }
    }

    /// The limit in bytes (1 MB = 1024 × 1024 bytes, as in 3.x), or `None` for no limit.
    pub fn bytes(self) -> Option<u64> {
        match self {
            Self::Unlimited => None,
            Self::Megabytes(mb) => Some(mb.saturating_mul(1024 * 1024)),
        }
    }
}

/// Global settings used by the backup core.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Folder that contains one sub-folder of backups per profile.
    pub backup_base_dir: PathBuf,
    /// Backups kept per profile (at least 1).
    pub max_backups: u32,
    pub max_source_size: SizeLimit,
    pub compression: CompressionMode,
    /// Check free disk space before a backup.
    pub check_free_space: bool,
    /// Configuration lives in `<backup_base_dir>/.savestate` (portable mode).
    pub portable_config_only: bool,
    /// Timestamped snapshots kept in the `.savestate` mirror (0 = none).
    pub mirror_rotation_keep: u32,
    /// Fields not typed yet, kept as they were, in file order.
    pub extra: Map<String, Value>,
}

impl Settings {
    /// Settings of a first launch. The default backup folder depends on the
    /// computer, so the caller provides it.
    pub fn defaults(backup_base_dir: PathBuf) -> Self {
        Self {
            backup_base_dir,
            max_backups: DEFAULT_MAX_BACKUPS,
            max_source_size: SizeLimit::Megabytes(DEFAULT_MAX_SOURCE_SIZE_MB),
            compression: CompressionMode::Standard,
            check_free_space: true,
            portable_config_only: false,
            mirror_rotation_keep: 0,
            extra: Map::new(),
        }
    }
}

/// A field of `settings.json` that had an unusable value: the default was used
/// instead, as in 3.x.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSetting {
    pub field: &'static str,
    pub value: String,
}

/// Result of reading `settings.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub invalid: Vec<InvalidSetting>,
}

const KNOWN_KEYS: &[&str] = &[
    "schema_version",
    "backup_base_dir",
    "max_backups",
    "max_source_size_mb",
    "compression_mode",
    "check_free_space_enabled",
    "portable_config_only",
    "mirror_rotation_keep",
];

/// Reads `settings.json` text (3.x or 4.0). Missing fields get the 3.x
/// defaults; invalid values get the default and are listed in
/// [`LoadedSettings::invalid`].
///
/// # Errors
/// The text is not JSON, is not a JSON object, or was written by a newer
/// SaveState ([`ModelError::UnsupportedVersion`]). Unlike 3.x, a broken file is
/// an error and never looks like a first launch (bug 11 in the analysis).
pub fn read_settings(text: &str, default_backup_dir: &Path) -> Result<LoadedSettings, ModelError> {
    let root: Value = serde_json::from_str(text).map_err(ModelError::InvalidJson)?;
    let Value::Object(object) = root else {
        return Err(ModelError::NotAnObject);
    };
    if let Some(version) = strict_int(object.get("schema_version"))
        && version > SETTINGS_SCHEMA_VERSION
    {
        return Err(ModelError::UnsupportedVersion(version));
    }

    let mut invalid = Vec::new();
    let mut settings = Settings::defaults(default_backup_dir.to_path_buf());
    let mut reject = |field: &'static str, value: &Value| {
        invalid.push(InvalidSetting {
            field,
            value: value.to_string(),
        });
    };

    if let Some(value) = object.get("backup_base_dir") {
        match value.as_str().filter(|dir| !dir.is_empty()) {
            Some(dir) => settings.backup_base_dir = PathBuf::from(dir),
            None => reject("backup_base_dir", value),
        }
    }
    if let Some(value) = object.get("max_backups") {
        match strict_int(Some(value)).and_then(|n| u32::try_from(n).ok()) {
            Some(n) if n >= 1 => settings.max_backups = n,
            _ => reject("max_backups", value),
        }
    }
    if let Some(value) = object.get("max_source_size_mb") {
        match strict_int(Some(value)).and_then(SizeLimit::from_3x) {
            Some(limit) => settings.max_source_size = limit,
            None => reject("max_source_size_mb", value),
        }
    }
    if let Some(value) = object.get("compression_mode") {
        match value.as_str().and_then(CompressionMode::parse) {
            Some(mode) => settings.compression = mode,
            None => reject("compression_mode", value),
        }
    }
    if let Some(value) = object.get("check_free_space_enabled") {
        match value.as_bool() {
            Some(flag) => settings.check_free_space = flag,
            None => reject("check_free_space_enabled", value),
        }
    }
    settings.portable_config_only = truthy(object.get("portable_config_only"));
    if let Some(value) = object.get("mirror_rotation_keep") {
        // 3.x: int(value); zero or less means "no snapshots".
        match python_int(Some(value)) {
            Some(n) => settings.mirror_rotation_keep = u32::try_from(n.max(0)).unwrap_or(u32::MAX),
            None => reject("mirror_rotation_keep", value),
        }
    }
    settings.extra = unknown_fields(&object, KNOWN_KEYS);

    Ok(LoadedSettings { settings, invalid })
}

/// Writes `settings.json` text in the 4.0 layout (`schema_version: 2`).
///
/// # Errors
/// Only if JSON serialization fails, which does not happen for these values.
pub fn write_settings(settings: &Settings) -> Result<String, ModelError> {
    let mut object = Map::new();
    object.insert("schema_version".into(), SETTINGS_SCHEMA_VERSION.into());
    object.insert(
        "backup_base_dir".into(),
        settings
            .backup_base_dir
            .to_string_lossy()
            .into_owned()
            .into(),
    );
    object.insert("max_backups".into(), settings.max_backups.into());
    object.insert(
        "max_source_size_mb".into(),
        settings.max_source_size.to_3x().into(),
    );
    object.insert(
        "compression_mode".into(),
        settings.compression.as_str().into(),
    );
    object.insert(
        "check_free_space_enabled".into(),
        settings.check_free_space.into(),
    );
    object.insert(
        "portable_config_only".into(),
        settings.portable_config_only.into(),
    );
    object.insert(
        "mirror_rotation_keep".into(),
        settings.mirror_rotation_keep.into(),
    );
    for (key, value) in &settings.extra {
        object.insert(key.clone(), value.clone());
    }
    to_pretty_json(&Value::Object(object))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compression_aliases_are_read_and_canonical_name_written() {
        assert_eq!(
            CompressionMode::parse("best"),
            Some(CompressionMode::Maximum)
        );
        assert_eq!(
            CompressionMode::parse("none"),
            Some(CompressionMode::Stored)
        );
        assert_eq!(CompressionMode::parse("ultra"), None);
        assert_eq!(CompressionMode::Maximum.as_str(), "maximum");
        assert_eq!(CompressionMode::Standard.deflate_level(), Some(6));
        assert_eq!(CompressionMode::Stored.deflate_level(), None);
    }

    #[test]
    fn size_limit_from_3x_numbers() {
        assert_eq!(SizeLimit::from_3x(-1), Some(SizeLimit::Unlimited));
        assert_eq!(SizeLimit::from_3x(500), Some(SizeLimit::Megabytes(500)));
        assert_eq!(SizeLimit::from_3x(0), None);
        assert_eq!(SizeLimit::from_3x(-2), None);
        assert_eq!(SizeLimit::Megabytes(2).bytes(), Some(2 * 1024 * 1024));
        assert_eq!(SizeLimit::Unlimited.to_3x(), -1);
    }

    #[test]
    fn newer_schema_is_refused() {
        let error = read_settings(r#"{"schema_version": 3}"#, Path::new("D:/B")).unwrap_err();
        assert!(matches!(error, ModelError::UnsupportedVersion(3)));
    }
}
