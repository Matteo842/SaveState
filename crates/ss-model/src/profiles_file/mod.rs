//! Reading and writing `game_save_profiles.json`.
//!
//! Three layouts are read:
//! - **flat** (oldest 3.x): the whole file is `name -> path` or `name -> data`;
//! - **v1** (3.x): `{"__metadata__": {"version": 1}, "profiles": {...}}`;
//! - **v2** (4.0): the same envelope with `version: 2`, a `profile_id` in each
//!   profile and group members listed by id.
//!
//! Only v2 is written. Reading never touches the disk: paths that do not exist
//! are found at backup time, not here (3.x dropped old-format entries whose
//! folder was missing at load).
//!
//! Files: `read.rs` reads one entry, `groups.rs` checks group membership,
//! `write.rs` writes the v2 layout.

mod groups;
mod read;
mod write;

use std::collections::HashSet;

use serde_json::Value;

use crate::ModelError;
use crate::ids::ProfileId;
use crate::json::{strict_int, unknown_fields};
use crate::profile::{ProfileSet, UnreadableProfile, UnreadableReason};

pub use write::write_profiles;

/// File name of the profile list, same as 3.x.
pub const PROFILES_FILE_NAME: &str = "game_save_profiles.json";

/// `__metadata__.version` written by 4.0.
pub const PROFILES_FORMAT_VERSION: i64 = 2;

/// Layout of the file that was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilesFormat {
    Flat,
    V1,
    V2,
}

/// Result of reading the profile file.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedProfiles {
    pub set: ProfileSet,
    pub format: ProfilesFormat,
    /// What was migrated, repaired or skipped, in file order.
    pub issues: Vec<ProfileIssue>,
}

/// Something found while reading the profile file. The file is still read;
/// each issue says what was done about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileIssue {
    /// The entry is kept as raw JSON and written back unchanged, but cannot be used.
    Unreadable {
        profile: String,
        reason: UnreadableReason,
    },
    /// The profile had no `backup_folder_name`: one was made from its name,
    /// as 3.x does.
    BackupFolderAssigned { profile: String, folder: String },
    /// The stored `backup_folder_name` was not a safe folder name (for
    /// example `..`): a cleaned version is used.
    UnsafeBackupFolder {
        profile: String,
        stored: String,
        used: String,
    },
    /// Entries of `paths` that were not usable paths (not text, empty, a
    /// drive root) were dropped.
    InvalidPathsDropped { profile: String, count: usize },
    /// An emulator profile with a special handler uses one file; the other
    /// paths of the 3.x profile are not kept.
    ExtraPathsIgnored { profile: String, paths: Vec<String> },
    /// A value with the wrong type or range was ignored (the default applies).
    InvalidValueIgnored {
        profile: String,
        field: &'static str,
    },
    /// v2 file: the profile had no valid or unique `profile_id`; a new one was made.
    NewProfileId { profile: String },
    /// A group lists a profile that does not exist (or could not be read).
    GroupMemberMissing { group: String, member: String },
    /// A group lists another group; groups cannot be nested.
    GroupMemberIsGroup { group: String, member: String },
    /// A group lists the same profile twice.
    DuplicateGroupMember { group: String, member: String },
    /// Several groups list the same profile. It stays in `kept_in` only.
    ProfileInSeveralGroups {
        profile: String,
        kept_in: String,
        removed_from: Vec<String>,
    },
    /// The profile's `member_of_group` names a group that does not list it.
    /// 3.x hid such a profile from the list; 4.0 shows it.
    StaleMemberOfGroup { profile: String, group: String },
    /// A group lists the profile but the profile had no `member_of_group`.
    /// 3.x showed it outside the group and ignored the group settings; in 4.0
    /// it is a normal member.
    MemberOfGroupMissing { profile: String, group: String },
    /// A group without members.
    EmptyGroup { group: String },
    /// Several profiles use the same backup folder (compared ignoring case,
    /// as Windows does): their backups would mix and rotation would delete
    /// each other's zips.
    SharedBackupFolder {
        folder: String,
        profiles: Vec<String>,
    },
}

/// How serious an issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// An expected migration step.
    Info,
    /// Data that was wrong and has been repaired, skipped or must be checked.
    Warning,
}

impl ProfileIssue {
    pub fn severity(&self) -> Severity {
        match self {
            Self::BackupFolderAssigned { .. } | Self::MemberOfGroupMissing { .. } => Severity::Info,
            _ => Severity::Warning,
        }
    }
}

/// Fields written in `__metadata__`.
#[derive(Debug, Clone, Copy)]
pub struct WriteInfo<'a> {
    /// Local time of the save, ISO 8601 (3.x writes `datetime.now().isoformat()`).
    pub saved_at: &'a str,
    /// Program that wrote the file, for example `SaveState 4.0.0`.
    pub app: &'a str,
}

/// Reads the profile file. A profile without a stored id (every profile of a
/// 3.x file) gets [`ProfileId::from_name`], so the same file always gives the
/// same ids.
///
/// # Errors
/// The text is not a JSON object, has `__metadata__` without a `profiles`
/// object, or was written by a newer SaveState. Single broken profiles are
/// not errors: they become [`ProfileIssue`]s.
pub fn read_profiles(text: &str) -> Result<LoadedProfiles, ModelError> {
    let root: Value = serde_json::from_str(text).map_err(ModelError::InvalidJson)?;
    let Value::Object(root) = root else {
        return Err(ModelError::NotAnObject);
    };

    let mut set = ProfileSet::default();
    let (format, entries) = match root.get("__metadata__") {
        None => (ProfilesFormat::Flat, root),
        Some(metadata) => {
            let format = match metadata
                .as_object()
                .and_then(|m| strict_int(m.get("version")))
            {
                Some(PROFILES_FORMAT_VERSION) => ProfilesFormat::V2,
                Some(version) if version > PROFILES_FORMAT_VERSION => {
                    return Err(ModelError::UnsupportedVersion(version));
                }
                _ => ProfilesFormat::V1,
            };
            if let Some(metadata) = metadata.as_object() {
                set.metadata_extra = unknown_fields(metadata, &["version", "saved_at", "app"]);
            }
            let entries = match root.get("profiles") {
                None => return Err(ModelError::MissingProfilesKey),
                Some(Value::Object(entries)) => entries.clone(),
                Some(_) => return Err(ModelError::ProfilesNotAnObject),
            };
            set.top_level_extra = unknown_fields(&root, &["__metadata__", "profiles"]);
            (format, entries)
        }
    };

    let stored_ids = entries
        .values()
        .filter_map(|value| value.get("profile_id")?.as_str())
        .filter_map(ProfileId::parse)
        .collect();
    let mut reader = read::Reader {
        format,
        used_ids: HashSet::new(),
        stored_ids,
        issues: Vec::new(),
    };
    let mut pending = Vec::new();
    for (name, value) in entries {
        match reader.read_entry(&name, &value) {
            Ok(entry) => pending.push(entry),
            Err(reason) => {
                reader.issues.push(ProfileIssue::Unreadable {
                    profile: name.clone(),
                    reason,
                });
                set.unreadable.push(UnreadableProfile {
                    name,
                    raw: value,
                    reason,
                });
            }
        }
    }

    let mut issues = reader.issues;
    let from_3x = format != ProfilesFormat::V2;
    set.profiles = groups::resolve_groups(pending, from_3x, &mut issues);
    groups::report_shared_folders(&set, &mut issues);
    Ok(LoadedProfiles {
        set,
        format,
        issues,
    })
}
