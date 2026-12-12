//! Small value types that give a name to plain strings: profile id, backup
//! folder name, emulator key, Xbox title id.

use std::fmt;

use uuid::Uuid;

use crate::sanitize::{is_safe_folder_name, sanitize_folder_name};

/// Stable identity of a profile. New in 4.0: names can change, the id never
/// does. Group members and (later) favorites, notes and locks refer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProfileId(Uuid);

impl ProfileId {
    /// A new random id (UUID version 4).
    pub fn random() -> Self {
        Self(Uuid::new_v4())
    }

    /// A fixed id built from a number. Used by tests to get predictable ids.
    pub const fn from_u128(value: u128) -> Self {
        Self(Uuid::from_u128(value))
    }

    /// Reads an id written by [`ProfileId`]'s `Display` (hyphenated UUID).
    pub fn parse(text: &str) -> Option<Self> {
        Uuid::try_parse(text).ok().map(Self)
    }
}

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.hyphenated().fmt(f)
    }
}

/// Name of the profile's folder inside the backup folder
/// (`backup_folder_name` in 3.x). Chosen once when the profile is created and
/// never changed, so renaming a profile does not move its backups.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FolderName(String);

impl FolderName {
    /// The folder name 3.x derives from a profile name.
    pub fn from_profile_name(profile_name: &str) -> Self {
        Self(sanitize_folder_name(profile_name))
    }

    /// Accepts a stored folder name if it is one safe path component
    /// (see [`is_safe_folder_name`]).
    pub fn from_stored(stored: &str) -> Option<Self> {
        is_safe_folder_name(stored).then(|| Self(stored.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FolderName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Emulator name as written in the 3.x `emulator` field (`RetroArch`,
/// `DuckStation`, ...). Kept exactly as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmulatorKey(String);

impl EmulatorKey {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Xbox title id used by xemu profiles: 8 characters, stored in lower case.
/// Same rule as `_resolve_xemu_targets` in 3.x (trim, lower case, length 8).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TitleId(String);

impl TitleId {
    pub fn parse(text: &str) -> Option<Self> {
        let normalized = text.trim().to_lowercase();
        (normalized.chars().count() == 8).then_some(Self(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_id_text_round_trip() {
        let id = ProfileId::from_u128(42);
        assert_eq!(id.to_string(), "00000000-0000-0000-0000-00000000002a");
        assert_eq!(ProfileId::parse(&id.to_string()), Some(id));
        assert_eq!(ProfileId::parse("not-a-uuid"), None);
        assert_ne!(ProfileId::random(), ProfileId::random());
    }

    #[test]
    fn title_id_follows_3x_rule() {
        assert_eq!(TitleId::parse(" 4D53004E ").unwrap().as_str(), "4d53004e");
        assert!(TitleId::parse("123").is_none());
        assert!(TitleId::parse("123456789").is_none());
    }

    #[test]
    fn stored_folder_names() {
        assert!(FolderName::from_stored("Lantern Keep").is_some());
        assert!(FolderName::from_stored("..").is_none());
        assert_eq!(
            FolderName::from_profile_name("Star Courier: Remastered").as_str(),
            "Star Courier Remastered"
        );
    }
}
