//! Settings that really apply to one profile's backup.
//!
//! Priority, as in `get_effective_profile_settings` of 3.x:
//! group settings (if enabled) > profile overrides (if enabled) > global settings.

use crate::profile::{Profile, ProfileSet};
use crate::settings::{CompressionMode, Settings, SizeLimit};

/// Backup settings of one profile after applying group, profile and global values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveSettings {
    pub max_backups: u32,
    pub max_source_size: SizeLimit,
    pub compression: CompressionMode,
    /// Not part of group settings. 3.x applied the profile value only in the
    /// single "Backup" button and ignored it in silent backups; 4.0 applies it
    /// everywhere (bug 8 in the analysis).
    pub check_free_space: bool,
}

/// Effective settings of `profile`. For a group profile itself the global
/// settings are returned: each member is backed up with its own settings.
pub fn effective_settings(
    set: &ProfileSet,
    profile: &Profile,
    global: &Settings,
) -> EffectiveSettings {
    let mut effective = EffectiveSettings {
        max_backups: global.max_backups,
        max_source_size: global.max_source_size,
        compression: global.compression,
        check_free_space: global.check_free_space,
    };
    let Some(saves) = profile.as_saves() else {
        return effective;
    };

    let overrides = &saves.overrides;
    if overrides.enabled {
        apply(&mut effective.max_backups, overrides.max_backups);
        apply(&mut effective.max_source_size, overrides.max_source_size);
        apply(&mut effective.compression, overrides.compression);
        apply(&mut effective.check_free_space, overrides.check_free_space);
    }

    if let Some(group) = set.group_of(profile.id).and_then(Profile::as_group)
        && group.settings.enabled
    {
        apply(&mut effective.max_backups, group.settings.max_backups);
        apply(
            &mut effective.max_source_size,
            group.settings.max_source_size,
        );
        apply(&mut effective.compression, group.settings.compression);
    }
    effective
}

fn apply<T>(target: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *target = value;
    }
}
