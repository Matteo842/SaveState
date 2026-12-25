//! From the profiles the user chose to the profiles with saves: a group
//! stands for its members, a profile chosen twice (also through its group)
//! counts once.

use std::collections::HashSet;

use ss_model::{Profile, ProfileId, ProfileKind, SaveProfile};

use crate::context::AppContext;
use crate::error::ProfileError;

/// A profile left out, and why.
#[derive(Debug)]
pub struct Skipped {
    pub profile_id: ProfileId,
    /// `None` when no profile has this id.
    pub profile_name: Option<String>,
    pub problem: ProfileError,
}

impl Skipped {
    pub(crate) fn new(profile: &Profile, problem: ProfileError) -> Self {
        Self {
            profile_id: profile.id,
            profile_name: Some(profile.name.clone()),
            problem,
        }
    }
}

/// The profiles with saves behind `ids`, in order, and the ones that cannot
/// be used.
pub(crate) fn select<'a>(
    ctx: &'a AppContext,
    ids: &[ProfileId],
) -> (Vec<(&'a Profile, &'a SaveProfile)>, Vec<Skipped>) {
    let mut seen = HashSet::new();
    let mut chosen = Vec::new();
    let mut skipped = Vec::new();
    let mut take = |id: ProfileId, inside_group: bool| {
        if !seen.insert(id) {
            return;
        }
        let Some(profile) = ctx.profiles.get(id) else {
            skipped.push(Skipped {
                profile_id: id,
                profile_name: None,
                problem: ProfileError::UnknownProfile(id),
            });
            return;
        };
        match &profile.kind {
            ProfileKind::Saves(saves) => chosen.push((profile, saves)),
            ProfileKind::Group(_) if inside_group => {
                skipped.push(Skipped::new(profile, ProfileError::NestedGroup));
            }
            ProfileKind::Group(group) if group.members.is_empty() => {
                skipped.push(Skipped::new(profile, ProfileError::EmptyGroup));
            }
            ProfileKind::Group(_) => {}
        }
    };
    for &id in ids {
        take(id, false);
        if let Some(group) = ctx.profiles.get(id).and_then(Profile::as_group) {
            for &member in &group.members {
                take(member, true);
            }
        }
    }
    (chosen, skipped)
}
