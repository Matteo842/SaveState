//! Profiles and groups as typed values. A profile is either a set of saves to
//! back up, or a group of other profiles. What to back up and how is decided
//! by the type, never by "if this key exists" checks as in 3.x.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::ids::{EmulatorKey, FolderName, ProfileId, TitleId};
use crate::settings::{CompressionMode, SizeLimit};

/// One entry of the profile list.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub id: ProfileId,
    /// Visible name, unique in the list.
    pub name: String,
    pub kind: ProfileKind,
    /// Fields 4.0 does not use yet (icons, game executable, ...), kept as
    /// they were, in file order.
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProfileKind {
    /// A game (or emulator game) whose saves are backed up.
    Saves(SaveProfile),
    /// A group of profiles backed up together ("Matrioska" in 3.x).
    Group(Group),
}

impl Profile {
    pub fn as_saves(&self) -> Option<&SaveProfile> {
        match &self.kind {
            ProfileKind::Saves(saves) => Some(saves),
            ProfileKind::Group(_) => None,
        }
    }

    pub fn as_group(&self) -> Option<&Group> {
        match &self.kind {
            ProfileKind::Group(group) => Some(group),
            ProfileKind::Saves(_) => None,
        }
    }
}

/// A profile with saves on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveProfile {
    /// Folder of this profile inside the backup folder.
    pub backup_folder: FolderName,
    pub source: SaveSource,
    pub overrides: Overrides,
    /// `None` = the profile has no `auto_backup` field.
    pub auto_backup: Option<AutoBackup>,
}

/// What a backup of the profile contains.
#[derive(Debug, Clone, PartialEq)]
pub enum SaveSource {
    /// Plain files and folders.
    Files { paths: Vec<PathBuf> },
    /// Saves of an emulator.
    Emulator(EmulatorSave),
}

impl SaveSource {
    /// All paths on disk that the profile points to.
    pub fn paths(&self) -> Vec<&PathBuf> {
        match self {
            Self::Files { paths } | Self::Emulator(EmulatorSave::Plain { paths, .. }) => {
                paths.iter().collect()
            }
            Self::Emulator(EmulatorSave::Pcsx2Memcard { card, .. }) => vec![card],
            Self::Emulator(EmulatorSave::YmirBup { backup_ram, .. }) => vec![backup_ram],
            Self::Emulator(EmulatorSave::XemuTitle { hdd, .. }) => vec![hdd],
        }
    }
}

/// Emulator saves. The special kinds need their own handler (phase 2);
/// `Plain` is backed up like normal files.
#[derive(Debug, Clone, PartialEq)]
pub enum EmulatorSave {
    /// One game folder inside a PCSX2 memory card file (`.ps2`).
    /// 3.x: `emulator == "PCSX2"` with `save_dir`, card = first path.
    Pcsx2Memcard { card: PathBuf, save_dir: String },
    /// One save inside a Saturn backup RAM file of Ymir (`bup-int.bin`,
    /// `bup-ext*`). 3.x: `emulator` "ymir" (any case) with `saturn_save_id`.
    YmirBup {
        backup_ram: PathBuf,
        save_id: String,
    },
    /// One title inside the xemu hard disk image (QCOW2).
    /// 3.x: `emulator` "xemu" with `title_id` (or `id`) and `hdd_path`.
    XemuTitle { hdd: PathBuf, title_id: TitleId },
    /// Every other emulator: plain files and folders.
    Plain {
        emulator: EmulatorKey,
        paths: Vec<PathBuf>,
    },
}

/// Per-profile backup settings (`use_profile_overrides` + `overrides` in 3.x).
/// The values are kept even when `enabled` is false, so switching the option
/// back on in the editor shows them again (3.x does the same).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overrides {
    pub enabled: bool,
    pub max_backups: Option<u32>,
    pub compression: Option<CompressionMode>,
    pub max_source_size: Option<SizeLimit>,
    pub check_free_space: Option<bool>,
    /// Unknown fields inside `overrides`.
    pub extra: Map<String, Value>,
}

impl Overrides {
    /// True when there is nothing to write to the file.
    pub fn is_empty(&self) -> bool {
        !self.enabled
            && self.max_backups.is_none()
            && self.compression.is_none()
            && self.max_source_size.is_none()
            && self.check_free_space.is_none()
            && self.extra.is_empty()
    }
}

/// Automatic backup of one profile (`auto_backup` in 3.x).
#[derive(Debug, Clone, PartialEq)]
pub struct AutoBackup {
    pub enabled: bool,
    pub mode: AutoBackupMode,
    /// At least 1.
    pub interval_minutes: u32,
    /// Process names watched by [`AutoBackupMode::ProcessClose`], as written
    /// by the user (trimmed, empty names removed).
    pub process_names: Vec<String>,
    /// Upload to the cloud after the automatic backup.
    pub sync_online: bool,
    /// Unknown fields inside `auto_backup`.
    pub extra: Map<String, Value>,
}

/// Default interval of 3.x (`DEFAULT_INTERVAL_MINUTES`).
pub const DEFAULT_AUTO_BACKUP_INTERVAL_MINUTES: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoBackupMode {
    /// Every interval, only if the saves changed.
    IntervalChanged,
    /// Every interval, always.
    IntervalFixed,
    /// When the game process closes. Also the 3.x fallback for unknown modes.
    ProcessClose,
}

impl AutoBackupMode {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "interval_changed" => Some(Self::IntervalChanged),
            "interval_fixed" => Some(Self::IntervalFixed),
            "process_close" => Some(Self::ProcessClose),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::IntervalChanged => "interval_changed",
            Self::IntervalFixed => "interval_fixed",
            Self::ProcessClose => "process_close",
        }
    }
}

/// A group of profiles. A profile belongs to one group at most; membership
/// lives only here (3.x also wrote `member_of_group` in each member).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// Members in the order shown in the group.
    pub members: Vec<ProfileId>,
    pub settings: GroupSettings,
}

/// Group settings: when enabled they win over the members' own settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroupSettings {
    pub enabled: bool,
    pub max_backups: Option<u32>,
    pub compression: Option<CompressionMode>,
    pub max_source_size: Option<SizeLimit>,
    /// Unknown fields inside `settings`.
    pub extra: Map<String, Value>,
}

/// All profiles of `game_save_profiles.json`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProfileSet {
    /// Profiles in file order.
    pub profiles: Vec<Profile>,
    /// Entries that could not be read. They are written back unchanged, so
    /// nothing is lost (3.x skipped them and dropped them at the next save).
    pub unreadable: Vec<UnreadableProfile>,
    /// Unknown fields of `__metadata__`.
    pub metadata_extra: Map<String, Value>,
    /// Unknown top-level fields of the file.
    pub top_level_extra: Map<String, Value>,
}

/// An entry of the profile file that 4.0 cannot use, kept as raw JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadableProfile {
    pub name: String,
    pub raw: Value,
    pub reason: UnreadableReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnreadableReason {
    /// The value is not an object and not a path string.
    NotAnObject,
    /// No usable `paths` list or `path` string (3.x skips these too).
    NoSavePaths,
    /// A group without a `profiles` list (3.x skips these too).
    GroupWithoutMemberList,
    /// An xemu profile without an 8-character title id. 3.x lists it but
    /// every backup of it fails.
    InvalidXemuTitleId,
}

impl ProfileSet {
    pub fn get(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn find_by_name(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|profile| profile.name == name)
    }

    /// The group that contains `id`, if any.
    pub fn group_of(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|profile| {
            profile
                .as_group()
                .is_some_and(|group| group.members.contains(&id))
        })
    }

    /// Profiles shown in the list: groups and profiles outside any group.
    pub fn visible(&self) -> impl Iterator<Item = &Profile> {
        self.profiles
            .iter()
            .filter(|profile| profile.as_group().is_some() || self.group_of(profile.id).is_none())
    }

    /// Members of a group, in group order. Empty for a profile that is not a group.
    pub fn members_of(&self, group: &Profile) -> Vec<&Profile> {
        match group.as_group() {
            Some(g) => g.members.iter().filter_map(|id| self.get(*id)).collect(),
            None => Vec::new(),
        }
    }
}
