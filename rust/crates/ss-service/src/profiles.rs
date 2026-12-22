//! Deleting profiles, and groups (3.x `handle_delete_profile`,
//! `create_group_profile`, `update_group_profile`, `ungroup_profile`).
//!
//! What 3.x does, kept on purpose:
//! - deleting a profile never deletes its backups ("This does not delete
//!   already created backup files."); only an empty backup folder goes;
//! - deleting a group never deletes its members: they become visible
//!   again;
//! - a profile that leaves its group as the last member takes the empty
//!   group with it;
//! - no group inside a group, a profile is in one group at most.
//!
//! Differences, each with a `differs_from_3x_` test:
//! - the empty backup folder removed is the profile's own folder
//!   (`backup_folder_name`); 3.x looked at `<backups>/<profile name>`,
//!   which is another folder when the name has characters a folder cannot
//!   have, so the empty folder stayed and a folder of another profile
//!   could have been the one checked;
//! - the star and the note of a deleted profile go with it (see
//!   `library::remove_profile_entries`);
//! - a member name that does not exist is refused; 3.x left it out
//!   without a word.

use std::fs;
use std::io;

use jiff::ZonedDateTime;
use serde::{Deserialize, Serialize};
use serde_json::Map;
use ss_model::{
    CompressionMode, Group, GroupSettings, Profile, ProfileId, ProfileKind, ProfileSet, SizeLimit,
};

use crate::controller::rename_shortcut_target;
use crate::error::ServiceError;
use crate::guard::check;
use crate::icons::{
    IconChange, custom_icon, forget_cached_icon, remove_custom_icon, set_custom_icon,
    store_custom_icon,
};
use crate::library::{remove_profile_entries, rename_profile_entries};
use crate::service::{AppService, profile_id};

/// What a profile or group deletion did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDeleted {
    pub name: String,
    pub was_group: bool,
    /// The members of a deleted group: visible again, not deleted.
    pub ungrouped: Vec<String>,
    /// The group that went with its last member.
    pub group_deleted: Option<String>,
    /// The profile's backup folder (none for a group).
    pub backup_folder: Option<String>,
    /// The backup folder was empty and was removed.
    pub backup_folder_removed: bool,
    /// Backups left in the backup folder (never deleted here).
    pub backups_kept: usize,
}

/// Group settings: when `enabled` they win over the members' own settings
/// (3.x `settings` of a group). Missing values keep the global ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSettingsEdit {
    pub enabled: bool,
    pub max_backups: Option<u32>,
    /// `standard`, `maximum`, `stored` (or the old `fast`).
    pub compression: Option<String>,
    /// MB, `-1` = no limit (the 3.x number).
    pub max_source_size_mb: Option<i64>,
}

/// A change to a group; `None` keeps what is there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupEdit {
    /// Id of the group.
    pub group: String,
    pub name: Option<String>,
    /// The whole new member list (ids or names), in order.
    pub members: Option<Vec<String>>,
    pub settings: Option<GroupSettingsEdit>,
    #[serde(default)]
    pub icon: Option<IconChange>,
}

/// A group to create.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGroup {
    pub name: String,
    /// Ids or names.
    pub members: Vec<String>,
    #[serde(default)]
    pub settings: Option<GroupSettingsEdit>,
    #[serde(default)]
    pub icon: Option<IconChange>,
}

/// What the group dialog shows, for a new group or an existing one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupEditView {
    /// `None` for a new group.
    pub group: Option<String>,
    pub name: String,
    pub has_custom_icon: bool,
    /// See `ProfileRow::icon`.
    pub icon: Option<String>,
    /// The profiles that can be in this group: not other groups, not the
    /// members of other groups. By name.
    pub profiles: Vec<GroupMemberView>,
    /// Names of the other profiles and groups, also the hidden members of
    /// groups: this group cannot have one of them.
    pub taken_names: Vec<String>,
    /// The group's values, with the global one where it has none.
    pub settings: GroupSettingsEdit,
    /// The global values ("Reset to Defaults").
    pub defaults: GroupSettingsEdit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberView {
    pub id: String,
    pub name: String,
    pub member: bool,
}

impl AppService {
    /// Deletes a profile, or a group (its members stay, visible again).
    /// Backups are never deleted; the profile's backup folder is removed
    /// only when it is empty.
    ///
    /// # Errors
    /// Busy, unknown profile, outside the sandbox, or a file cannot be
    /// saved.
    pub fn delete_profile(&self, profile: &str) -> Result<ProfileDeleted, ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let target = ctx
            .profiles
            .get(id)
            .ok_or_else(|| ServiceError::UnknownProfile(profile.to_string()))?
            .clone();
        let mut store = self.store();
        let config_dir = store.location().dir.clone();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        let backup_folder = target
            .as_saves()
            .map(|saves| ctx.profile_dir(&saves.backup_folder));
        if let Some(folder) = &backup_folder {
            check(self.sandbox(), folder)?;
        }

        let mut deleted = ProfileDeleted {
            name: target.name.clone(),
            was_group: target.as_group().is_some(),
            ungrouped: ctx
                .profiles
                .members_of(&target)
                .iter()
                .map(|member| member.name.clone())
                .collect(),
            group_deleted: None,
            backup_folder: backup_folder.as_ref().map(|f| f.display().to_string()),
            backup_folder_removed: false,
            backups_kept: 0,
        };
        let mut icons: Vec<_> = custom_icon(&target.extra).into_iter().collect();
        let mut gone_group = None;
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            gone_group = remove_entry(profiles, id);
        })?;
        if let Some(group) = &gone_group {
            icons.extend(
                ctx.profiles
                    .find_by_name(group)
                    .and_then(|g| custom_icon(&g.extra)),
            );
        }
        for icon in &icons {
            remove_custom_icon(&config_dir, store.profiles(), icon);
        }
        drop(store);
        forget_cached_icon(&config_dir, id);
        remove_profile_entries(&config_dir, &target.name)?;
        if let Some(group) = &gone_group {
            remove_profile_entries(&config_dir, group)?;
        }
        deleted.group_deleted = gone_group;
        if let Some(folder) = &backup_folder {
            let (removed, kept) = remove_if_empty(folder);
            deleted.backup_folder_removed = removed;
            deleted.backups_kept = kept;
            if removed {
                tracing::info!("Its empty backup folder was removed: {}", folder.display());
            } else if folder.is_dir() {
                tracing::info!(
                    "Its backups stay: {} in {}",
                    ss_log::count(kept, "file"),
                    folder.display()
                );
            }
        }
        Ok(deleted)
    }

    /// The values of the group dialog; `None` = for a new group.
    ///
    /// # Errors
    /// Unknown group, or not a group.
    pub fn group_for_edit(&self, group: Option<&str>) -> Result<GroupEditView, ServiceError> {
        let ctx = self.context();
        let current = group
            .map(|group| {
                let id = profile_id(&ctx, group)?;
                ctx.profiles
                    .get(id)
                    .and_then(|profile| Some((profile, profile.as_group()?)))
                    .ok_or_else(|| ServiceError::NotAGroup(group.to_string()))
            })
            .transpose()?;
        let id = current.map(|(profile, _)| profile.id);
        let mut profiles: Vec<GroupMemberView> = ctx
            .profiles
            .profiles
            .iter()
            .filter(|profile| profile.as_group().is_none())
            .filter_map(|profile| {
                let owner = ctx.profiles.group_of(profile.id).map(|group| group.id);
                (owner.is_none() || owner == id).then(|| GroupMemberView {
                    id: profile.id.to_string(),
                    name: profile.name.clone(),
                    member: owner.is_some(),
                })
            })
            .collect();
        profiles.sort_by_cached_key(|profile| profile.name.to_lowercase());
        let defaults = GroupSettingsEdit {
            enabled: false,
            max_backups: Some(ctx.settings.max_backups),
            compression: Some(ctx.settings.compression.as_str().to_string()),
            max_source_size_mb: Some(ctx.settings.max_source_size.to_3x()),
        };
        let settings = current.map_or_else(
            || defaults.clone(),
            |(_, group)| {
                let own = &group.settings;
                GroupSettingsEdit {
                    enabled: own.enabled,
                    max_backups: own.max_backups.or(defaults.max_backups),
                    compression: own
                        .compression
                        .map(|mode| mode.as_str().to_string())
                        .or_else(|| defaults.compression.clone()),
                    max_source_size_mb: own
                        .max_source_size
                        .map(SizeLimit::to_3x)
                        .or(defaults.max_source_size_mb),
                }
            },
        );
        Ok(GroupEditView {
            group: id.map(|id| id.to_string()),
            name: current.map_or_else(String::new, |(profile, _)| profile.name.clone()),
            has_custom_icon: current.is_some_and(|(p, _)| custom_icon(&p.extra).is_some()),
            icon: current.and_then(|(profile, _)| crate::icons::IconPlaces::of(profile).key()),
            profiles,
            taken_names: ctx
                .profiles
                .profiles
                .iter()
                .filter(|profile| Some(profile.id) != id)
                .map(|profile| profile.name.clone())
                .collect(),
            settings,
            defaults,
        })
    }

    /// [`AppService::add_group`] without an icon.
    ///
    /// # Errors
    /// See [`AppService::add_group`].
    pub fn create_group(
        &self,
        name: &str,
        members: &[String],
        settings: Option<&GroupSettingsEdit>,
    ) -> Result<String, ServiceError> {
        self.add_group(&NewGroup {
            name: name.to_string(),
            members: members.to_vec(),
            settings: settings.cloned(),
            icon: None,
        })
    }

    /// Creates a group of existing profiles. Returns its id.
    ///
    /// # Errors
    /// Empty or taken name, no members, an unknown member, a group as a
    /// member, a member already in another group, a value out of range, an
    /// icon that is not one, outside the sandbox, or a file cannot be
    /// saved.
    pub fn add_group(&self, new: &NewGroup) -> Result<String, ServiceError> {
        let name = new.name.trim();
        if name.is_empty() {
            return Err(ServiceError::ProfileNameEmpty);
        }
        let settings = new.settings.as_ref().map(checked_settings).transpose()?;
        let mut store = self.store();
        let config_dir = store.location().dir.clone();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        let profiles = store.profiles();
        if profiles.find_by_name(name).is_some() {
            return Err(ServiceError::ProfileExists(name.to_string()));
        }
        let members = checked_members(profiles, &new.members, None)?;
        let mut extra = Map::new();
        if let Some(change) = &new.icon {
            let icon = store_custom_icon(&config_dir, name, change)?;
            set_custom_icon(&mut extra, icon.as_deref());
        }
        let id = ProfileId::random();
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            profiles.profiles.push(Profile {
                id,
                name: name.to_string(),
                kind: ProfileKind::Group(Group {
                    members,
                    settings: settings.unwrap_or_default(),
                }),
                extra,
            });
        })?;
        Ok(id.to_string())
    }

    /// Renames a group, changes its members, settings or icon. Profiles that
    /// leave the group become visible again. Returns the group's name.
    ///
    /// # Errors
    /// Unknown group or not a group, empty or taken name, no members, an
    /// unknown member, a group as a member, a member of another group, a
    /// value out of range, outside the sandbox, or the file cannot be
    /// saved.
    pub fn update_group(&self, edit: &GroupEdit) -> Result<String, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, &edit.group)?;
        let old = ctx
            .profiles
            .get(id)
            .filter(|profile| profile.as_group().is_some())
            .ok_or_else(|| ServiceError::NotAGroup(edit.group.clone()))?;
        let old_name = old.name.clone();
        let name = match edit.name.as_deref().map(str::trim) {
            Some("") => return Err(ServiceError::ProfileNameEmpty),
            Some(name) => name.to_string(),
            None => old_name.clone(),
        };
        let settings = edit.settings.as_ref().map(checked_settings).transpose()?;
        let mut store = self.store();
        let config_dir = store.location().dir.clone();
        self.before_change(&store)?;
        check(self.sandbox(), &store.settings().backup_base_dir)?;
        let profiles = store.profiles();
        if profiles
            .find_by_name(&name)
            .is_some_and(|other| other.id != id)
        {
            return Err(ServiceError::ProfileExists(name));
        }
        let members = edit
            .members
            .as_deref()
            .map(|members| checked_members(profiles, members, Some(id)))
            .transpose()?;
        let icon = edit
            .icon
            .as_ref()
            .map(|change| store_custom_icon(&config_dir, &name, change))
            .transpose()?;
        let mut old_icon = None;
        store.update_profiles(&ZonedDateTime::now(), |profiles| {
            let Some(profile) = profiles.profiles.iter_mut().find(|p| p.id == id) else {
                return;
            };
            profile.name.clone_from(&name);
            if let Some(icon) = &icon {
                old_icon = set_custom_icon(&mut profile.extra, icon.as_deref());
            }
            if let ProfileKind::Group(group) = &mut profile.kind {
                if let Some(members) = members {
                    group.members = members;
                }
                if let Some(settings) = settings {
                    // Unknown keys of the old settings stay.
                    let extra = std::mem::take(&mut group.settings.extra);
                    group.settings = GroupSettings { extra, ..settings };
                }
            }
        })?;
        if let Some(old_icon) = old_icon {
            remove_custom_icon(&config_dir, store.profiles(), &old_icon);
        }
        if old_name != name {
            rename_profile_entries(&config_dir, &old_name, &name)?;
            rename_shortcut_target(&mut store, &old_name, &name);
        }
        Ok(name)
    }
}

/// Removes the profile or group `id`. A group's members stay (membership
/// lives only in the group). A member leaves its group; a group left empty
/// is removed too and its name returned (3.x `remove_profile_from_group`).
fn remove_entry(profiles: &mut ProfileSet, id: ProfileId) -> Option<String> {
    profiles.profiles.retain(|profile| profile.id != id);
    let mut emptied = None;
    for profile in &mut profiles.profiles {
        if let ProfileKind::Group(group) = &mut profile.kind
            && group.members.contains(&id)
        {
            group.members.retain(|member| *member != id);
            if group.members.is_empty() {
                emptied = Some(profile.id);
            }
        }
    }
    let emptied = emptied?;
    let name = profiles.get(emptied).map(|group| group.name.clone());
    profiles.profiles.retain(|profile| profile.id != emptied);
    name
}

/// Removes `folder` when it holds nothing. Returns (removed, entries left).
/// A folder that is a link is left alone.
fn remove_if_empty(folder: &std::path::Path) -> (bool, usize) {
    let Ok(meta) = fs::symlink_metadata(folder) else {
        return (false, 0);
    };
    if !meta.is_dir() {
        return (false, 0);
    }
    let left = fs::read_dir(folder).map_or(0, Iterator::count);
    if left > 0 {
        return (false, left);
    }
    // `remove_dir` refuses a folder that got a file meanwhile.
    match fs::remove_dir(folder) {
        Ok(()) => (true, 0),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (false, 0),
        Err(_) => (false, fs::read_dir(folder).map_or(0, Iterator::count)),
    }
}

/// The member ids, in the given order (a name given twice counts once).
fn checked_members(
    profiles: &ProfileSet,
    members: &[String],
    group: Option<ProfileId>,
) -> Result<Vec<ProfileId>, ServiceError> {
    let mut ids: Vec<ProfileId> = Vec::new();
    for member in members {
        let profile = ProfileId::parse(member)
            .and_then(|id| profiles.get(id))
            .or_else(|| profiles.find_by_name(member))
            .ok_or_else(|| ServiceError::UnknownProfile(member.clone()))?;
        if profile.as_group().is_some() {
            return Err(ServiceError::NestedGroup(profile.name.clone()));
        }
        if let Some(other) = profiles.group_of(profile.id)
            && Some(other.id) != group
        {
            return Err(ServiceError::AlreadyInGroup {
                profile: profile.name.clone(),
                group: other.name.clone(),
            });
        }
        if !ids.contains(&profile.id) {
            ids.push(profile.id);
        }
    }
    if ids.is_empty() {
        return Err(ServiceError::GroupWithoutMembers);
    }
    Ok(ids)
}

fn checked_settings(edit: &GroupSettingsEdit) -> Result<GroupSettings, ServiceError> {
    // 1-999: the range of the 3.x spin box.
    if let Some(max) = edit.max_backups
        && !(1..=999).contains(&max)
    {
        return Err(ServiceError::InvalidValue("max_backups"));
    }
    let compression = edit
        .compression
        .as_deref()
        .map(|text| {
            CompressionMode::parse(text).ok_or(ServiceError::InvalidValue("compression_mode"))
        })
        .transpose()?;
    let max_source_size = edit
        .max_source_size_mb
        .map(|mb| SizeLimit::from_3x(mb).ok_or(ServiceError::InvalidValue("max_source_size_mb")))
        .transpose()?;
    Ok(GroupSettings {
        enabled: edit.enabled,
        max_backups: edit.max_backups,
        compression,
        max_source_size,
        extra: Map::new(),
    })
}
