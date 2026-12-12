//! Data types of SaveState 4.0: profiles, groups and global settings, plus
//! reading every 3.x layout of `game_save_profiles.json` and `settings.json`.
//!
//! This crate never touches the disk: it turns JSON text into typed values and
//! back. Finding, reading and writing the files is the job of `ss-store`.
//!
//! Rules kept from 3.x are written next to the code that ports them; every
//! intended difference from 3.x is named in a test.

mod effective;
mod ids;
mod json;
mod profile;
mod profiles_file;
mod sanitize;
mod settings;

pub use effective::{EffectiveSettings, effective_settings};
pub use ids::{EmulatorKey, FolderName, ProfileId, TitleId};
pub use profile::{
    AutoBackup, AutoBackupMode, DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES, EmulatorSave, Group,
    GroupSettings, Overrides, Profile, ProfileKind, ProfileSet, SaveProfile, SaveSource,
    UnreadableProfile, UnreadableReason,
};
pub use profiles_file::{
    LoadedProfiles, PROFILES_FILE_NAME, PROFILES_FORMAT_VERSION, ProfileIssue, ProfilesFormat,
    Severity, WriteInfo, read_profiles, write_profiles,
};
pub use sanitize::{INVALID_NAME_FALLBACK, is_safe_folder_name, sanitize_folder_name};
pub use settings::{
    CompressionMode, DEFAULT_MAX_BACKUPS, DEFAULT_MAX_SOURCE_SIZE_MB, InvalidSetting,
    LoadedSettings, SETTINGS_FILE_NAME, SETTINGS_SCHEMA_VERSION, Settings, SizeLimit,
    read_settings, write_settings,
};

/// Errors that stop a whole file from being read or written.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("not valid JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    #[error("the file does not contain a JSON object")]
    NotAnObject,
    #[error("`__metadata__` is present but `profiles` is missing")]
    MissingProfilesKey,
    #[error("`profiles` is not a JSON object")]
    ProfilesNotAnObject,
    #[error("written by a newer SaveState (format version {0})")]
    UnsupportedVersion(i64),
    #[error("two profiles are named {0:?}")]
    DuplicateName(String),
    #[error("JSON serialization failed: {0}")]
    Serialize(#[source] serde_json::Error),
    #[error("JSON output is not valid UTF-8")]
    NotUtf8,
}
