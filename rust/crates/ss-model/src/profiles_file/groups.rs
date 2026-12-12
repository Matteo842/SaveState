//! Group membership: turns the member names (3.x) or ids (4.0) of each group
//! into profile ids and applies the rules: members exist, are not groups,
//! appear once, and belong to one group only.

use std::collections::HashMap;

use super::ProfileIssue;
use super::read::{MemberRef, Pending};
use crate::ids::ProfileId;
use crate::profile::{Profile, ProfileKind, ProfileSet};

/// Index of a profile in the `pending` list.
type Index = usize;

/// Resolves group members and returns the final profiles, in file order.
/// `from_3x`: the file comes from 3.x, so each member also names its group
/// in `member_of_group` (4.0 does not write that field).
pub(super) fn resolve_groups(
    pending: Vec<Pending>,
    from_3x: bool,
    issues: &mut Vec<ProfileIssue>,
) -> Vec<Profile> {
    let (mut members, claims) = collect_members(&pending, issues);
    let owner = keep_one_group_per_profile(&pending, &claims, &mut members, issues);
    if from_3x {
        compare_with_member_of_group(&pending, &owner, issues);
    }

    let ids: Vec<ProfileId> = pending.iter().map(|p| p.profile.id).collect();
    pending
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let mut profile = entry.profile;
            if let ProfileKind::Group(group) = &mut profile.kind {
                let list = members.remove(&index).unwrap_or_default();
                if list.is_empty() {
                    issues.push(ProfileIssue::EmptyGroup {
                        group: profile.name.clone(),
                    });
                }
                group.members = list.into_iter().map(|m| ids[m]).collect();
            }
            profile
        })
        .collect()
}

/// Returns, for each group, its valid members in order, and for each
/// profile the groups that list it (in file order).
fn collect_members(
    pending: &[Pending],
    issues: &mut Vec<ProfileIssue>,
) -> (HashMap<Index, Vec<Index>>, HashMap<Index, Vec<Index>>) {
    let by_name: HashMap<&str, Index> = pending
        .iter()
        .enumerate()
        .map(|(index, p)| (p.profile.name.as_str(), index))
        .collect();
    let by_id: HashMap<String, Index> = pending
        .iter()
        .enumerate()
        .map(|(index, p)| (p.profile.id.to_string(), index))
        .collect();

    let mut members: HashMap<Index, Vec<Index>> = HashMap::new();
    let mut claims: HashMap<Index, Vec<Index>> = HashMap::new();
    for (group_index, group) in pending.iter().enumerate() {
        if group.profile.as_group().is_none() {
            continue;
        }
        let group_name = &group.profile.name;
        let list = members.entry(group_index).or_default();
        for member_ref in &group.member_refs {
            let (label, found) = match member_ref {
                MemberRef::Name(name) => (name.clone(), by_name.get(name.as_str()).copied()),
                MemberRef::Id(id) => (id.clone(), by_id.get(id).copied()),
            };
            let Some(member_index) = found else {
                issues.push(ProfileIssue::GroupMemberMissing {
                    group: group_name.clone(),
                    member: label,
                });
                continue;
            };
            let member_name = pending[member_index].profile.name.clone();
            if pending[member_index].profile.as_group().is_some() {
                issues.push(ProfileIssue::GroupMemberIsGroup {
                    group: group_name.clone(),
                    member: member_name,
                });
            } else if list.contains(&member_index) {
                issues.push(ProfileIssue::DuplicateGroupMember {
                    group: group_name.clone(),
                    member: member_name,
                });
            } else {
                list.push(member_index);
                claims.entry(member_index).or_default().push(group_index);
            }
        }
    }
    (members, claims)
}

/// A profile listed by several groups stays in the one its 3.x
/// `member_of_group` names, otherwise in the first one. Returns the group of
/// each member.
fn keep_one_group_per_profile(
    pending: &[Pending],
    claims: &HashMap<Index, Vec<Index>>,
    members: &mut HashMap<Index, Vec<Index>>,
    issues: &mut Vec<ProfileIssue>,
) -> HashMap<Index, Index> {
    let mut owner = HashMap::new();
    for (member_index, entry) in pending.iter().enumerate() {
        let Some(groups) = claims.get(&member_index) else {
            continue;
        };
        let hint = entry.member_of_group.as_deref();
        let kept = groups
            .iter()
            .copied()
            .find(|g| Some(pending[*g].profile.name.as_str()) == hint)
            .unwrap_or(groups[0]);
        owner.insert(member_index, kept);
        if groups.len() == 1 {
            continue;
        }
        let removed: Vec<Index> = groups.iter().copied().filter(|g| *g != kept).collect();
        for group_index in &removed {
            if let Some(list) = members.get_mut(group_index) {
                list.retain(|m| *m != member_index);
            }
        }
        issues.push(ProfileIssue::ProfileInSeveralGroups {
            profile: entry.profile.name.clone(),
            kept_in: pending[kept].profile.name.clone(),
            removed_from: removed
                .iter()
                .map(|g| pending[*g].profile.name.clone())
                .collect(),
        });
    }
    owner
}

/// Reports where the 3.x `member_of_group` of a profile disagrees with the
/// group lists, which are the only source of membership in 4.0.
fn compare_with_member_of_group(
    pending: &[Pending],
    owner: &HashMap<Index, Index>,
    issues: &mut Vec<ProfileIssue>,
) {
    for (index, entry) in pending.iter().enumerate() {
        let group_name = owner.get(&index).map(|g| pending[*g].profile.name.clone());
        match (&entry.member_of_group, group_name) {
            (Some(hint), Some(group)) if *hint == group => {}
            (Some(hint), _) => issues.push(ProfileIssue::StaleMemberOfGroup {
                profile: entry.profile.name.clone(),
                group: hint.clone(),
            }),
            (None, Some(group)) => issues.push(ProfileIssue::MemberOfGroupMissing {
                profile: entry.profile.name.clone(),
                group,
            }),
            (None, None) => {}
        }
    }
}

/// Reports profiles that share a backup folder (ignoring case, as Windows does).
pub(super) fn report_shared_folders(set: &ProfileSet, issues: &mut Vec<ProfileIssue>) {
    let mut by_folder: Vec<(String, Vec<String>)> = Vec::new();
    for profile in &set.profiles {
        let Some(saves) = profile.as_saves() else {
            continue;
        };
        let key = saves.backup_folder.as_str().to_lowercase();
        match by_folder.iter_mut().find(|(folder, _)| *folder == key) {
            Some((_, names)) => names.push(profile.name.clone()),
            None => by_folder.push((key, vec![profile.name.clone()])),
        }
    }
    for (folder, profiles) in by_folder {
        if profiles.len() > 1 {
            issues.push(ProfileIssue::SharedBackupFolder { folder, profiles });
        }
    }
}
