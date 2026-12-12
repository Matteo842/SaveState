//! Restore through the engine: the profile gives the destinations, the
//! engine adds its own checks to the ones of `ss_archive::plan_restore`,
//! then the archive crate does the work.

use std::path::Path;

use ss_archive::{
    BackupFile, Observer, RestoreError, RestorePlan, RestoreReport, list_backups, plan_restore,
    restore, same_file,
};
use ss_model::{Profile, ProfileId, SaveProfile};

use crate::checks::{backup_folder, check_overlap};
use crate::context::AppContext;
use crate::error::ProfileError;
use crate::handler::SaveHandler;
use crate::select::{Skipped, select};

/// A backup of a profile, as the restore window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedBackup {
    pub file: BackupFile,
    /// Locked in 3.x (`locked_backups.json`): rotation never deletes it.
    pub locked: bool,
}

/// The backups of a profile, newest first.
///
/// # Errors
/// Unknown profile, a group, or a backup folder that cannot be read.
pub fn list_profile_backups(
    ctx: &AppContext,
    id: ProfileId,
) -> Result<Vec<ListedBackup>, ProfileError> {
    let (profile, saves) = saves_profile(ctx, id)?;
    let folder = ctx.profile_dir(&saves.backup_folder);
    let time_zone = ctx.clock.now().time_zone().clone();
    let files = list_backups(&folder, &time_zone).map_err(|source| ProfileError::List {
        path: folder.clone(),
        source,
    })?;
    let lock = ctx.locked.of(&profile.name);
    Ok(files
        .into_iter()
        .map(|file| ListedBackup {
            locked: lock.is_some_and(|lock| same_file(lock, &file.path)),
            file,
        })
        .collect())
}

/// Something the user should see before the restore starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreWarning {
    /// The backup was made by a profile with another name (3.x shows the
    /// same warning).
    OtherProfile { archive_profile: String },
}

/// A checked restore of one profile, ready to run.
#[derive(Debug)]
pub struct ProfileRestore {
    pub profile_id: ProfileId,
    pub profile_name: String,
    pub plan: RestorePlan,
    pub warnings: Vec<RestoreWarning>,
}

/// Checks a restore of `archive` into the save paths of a profile. Writes
/// nothing.
///
/// On top of the archive checks, no save path may be inside the backup
/// folder or contain it: replacing such a folder would replace backups.
///
/// # Errors
/// See [`ProfileError`]; [`ProfileError::Restore`] holds the archive checks.
pub fn plan_profile_restore(
    ctx: &AppContext,
    id: ProfileId,
    archive: &Path,
) -> Result<ProfileRestore, ProfileError> {
    let (profile, saves) = saves_profile(ctx, id)?;
    plan_for(ctx, profile, saves, archive)
}

/// Restores planned for the newest backup of each profile: what the 3.x
/// group restore does after the user picks the members.
#[derive(Debug)]
pub struct LatestRestorePlan {
    pub restores: Vec<ProfileRestore>,
    pub skipped: Vec<Skipped>,
}

/// Plans the restore of the newest backup of each profile; a group stands
/// for its members. A profile that fails a check is skipped, the others
/// are still planned.
pub fn plan_latest_restore(ctx: &AppContext, ids: &[ProfileId]) -> LatestRestorePlan {
    let (chosen, mut skipped) = select(ctx, ids);
    let mut restores = Vec::new();
    for (profile, saves) in chosen {
        match latest(ctx, profile.id)
            .and_then(|archive| plan_for(ctx, profile, saves, &archive.file.path))
        {
            Ok(restore) => restores.push(restore),
            Err(problem) => skipped.push(Skipped::new(profile, problem)),
        }
    }
    LatestRestorePlan { restores, skipped }
}

/// Runs a restore made by [`plan_profile_restore`] or
/// [`plan_latest_restore`].
///
/// # Errors
/// See [`ss_archive::restore`]: every error but
/// [`RestoreError::SwapNotUndone`] leaves the saves as they were.
pub fn run_restore(
    restore_plan: ProfileRestore,
    observer: &mut dyn Observer,
) -> Result<RestoreReport, RestoreError> {
    restore(restore_plan.plan, observer)
}

fn saves_profile(
    ctx: &AppContext,
    id: ProfileId,
) -> Result<(&Profile, &SaveProfile), ProfileError> {
    let profile = ctx
        .profiles
        .get(id)
        .ok_or(ProfileError::UnknownProfile(id))?;
    let saves = profile.as_saves().ok_or(ProfileError::IsAGroup)?;
    Ok((profile, saves))
}

fn latest(ctx: &AppContext, id: ProfileId) -> Result<ListedBackup, ProfileError> {
    list_profile_backups(ctx, id)?
        .into_iter()
        .next()
        .ok_or(ProfileError::NoBackup)
}

fn plan_for(
    ctx: &AppContext,
    profile: &Profile,
    saves: &SaveProfile,
    archive: &Path,
) -> Result<ProfileRestore, ProfileError> {
    let handler = SaveHandler::for_profile(saves).map_err(ProfileError::HandlerMissing)?;
    let SaveHandler::Generic { paths } = &handler;
    let backup_folder = backup_folder(ctx).map_err(ProfileError::BackupFolder)?;
    check_overlap(paths, &backup_folder)?;
    let plan = plan_restore(archive, paths).map_err(ProfileError::Restore)?;
    let warnings = plan
        .manifest
        .as_ref()
        .and_then(|manifest| manifest.profile_name.clone())
        .filter(|name| *name != profile.name)
        .map(|archive_profile| RestoreWarning::OtherProfile { archive_profile })
        .into_iter()
        .collect();
    Ok(ProfileRestore {
        profile_id: profile.id,
        profile_name: profile.name.clone(),
        plan,
        warnings,
    })
}
