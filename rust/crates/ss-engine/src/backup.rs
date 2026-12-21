//! Backup: [`plan_backup`] checks everything and writes nothing;
//! [`run_backup`] writes the archives and rotates. Every trigger (button,
//! Backup All, group, shortcut, controller, auto-backup, command line)
//! calls these two functions, so the rules are the same everywhere. In 3.x
//! each trigger had its own copy of the checks, and they differed (bug 8).

use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::ZonedDateTime;
use ss_archive::{
    ArchiveError, BackupRequest, Observer, RotationReport, TEMPORARY_SUFFIX, UnreadableFile,
    UnreadablePolicy, WrittenBackup, backup_file_name, plan_sources, remove_stale_temporary_files,
    rotate, write_backup,
};
use ss_model::{
    EffectiveSettings, FolderName, Profile, ProfileId, SaveProfile, SizeLimit, effective_settings,
};
use ss_store::LockedBackups;

use crate::checks::{backup_folder, check_free_space, check_overlap, missing_paths};
use crate::context::AppContext;
use crate::error::{PlanError, ProfileError};
use crate::handler::SaveHandler;
use crate::select::{Skipped, select};

/// `Backup_*.zip.tmp` files older than this are left by a crash and removed.
const STALE_TEMPORARY_AFTER: Duration = Duration::from_hours(1);

/// How many seconds past the clock a backup name may move when the names
/// of the seconds before are taken (see [`free_backup_time`]).
const MAX_NAME_SHIFT: u64 = 60;

/// What started the backup. It changes nothing in the backup itself; it
/// goes to the log and to the events the GUI shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The "Backup" button with one profile selected.
    Button,
    BackupAll,
    /// The "Backup" button with several profiles selected.
    Selected,
    Group,
    /// A desktop shortcut (`--backup <profile>`).
    Shortcut,
    Controller,
    AutoBackup,
    Cli,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::BackupAll => "backup-all",
            Self::Selected => "selected",
            Self::Group => "group",
            Self::Shortcut => "shortcut",
            Self::Controller => "controller",
            Self::AutoBackup => "auto-backup",
            Self::Cli => "cli",
        }
    }
}

/// What to do when some save paths of a profile do not exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MissingPaths {
    /// Do not back up the profile (the default). A backup without part of
    /// the saves would count in the rotation and push out a complete one.
    #[default]
    Fail,
    /// The user chose to go on with the paths that exist (what the 3.x
    /// "Backup" button does without asking).
    Skip,
}

/// Choices the user can make before a backup. The defaults stop at the
/// first doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupOptions {
    pub missing_paths: MissingPaths,
    pub unreadable_files: UnreadablePolicy,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            missing_paths: MissingPaths::Fail,
            unreadable_files: UnreadablePolicy::Fail,
        }
    }
}

/// The backup of one profile, checked and ready to run.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupJob {
    pub profile_id: ProfileId,
    pub profile_name: String,
    pub folder: FolderName,
    /// `<backup folder>/<profile folder>`.
    pub profile_dir: PathBuf,
    /// Without the missing paths when they are skipped.
    pub handler: SaveHandler,
    pub settings: EffectiveSettings,
    pub files: usize,
    /// Size of the saves before compression.
    pub bytes: u64,
    /// Paths left out with [`MissingPaths::Skip`].
    pub missing: Vec<PathBuf>,
    /// Files left out with [`UnreadablePolicy::Skip`].
    pub unreadable: Vec<UnreadableFile>,
}

/// Everything [`run_backup`] will do. The GUI can show it (sizes, skipped
/// profiles) before running it.
#[derive(Debug)]
pub struct BackupPlan {
    pub trigger: Trigger,
    pub jobs: Vec<BackupJob>,
    pub skipped: Vec<Skipped>,
    pub unreadable_files: UnreadablePolicy,
}

impl BackupPlan {
    /// Size of all saves before compression.
    pub fn bytes(&self) -> u64 {
        self.jobs.iter().map(|job| job.bytes).sum()
    }
}

/// Checks the profiles and plans their backups. Writes nothing.
///
/// A group stands for its members, each with its own settings. A profile
/// that fails a check goes to [`BackupPlan::skipped`]; the others are still
/// planned, as 3.x does in Backup All. A profile given twice (also through
/// its group) is planned once.
///
/// # Errors
/// No profile given, or the backup folder cannot be used.
pub fn plan_backup(
    ctx: &AppContext,
    profiles: &[ProfileId],
    trigger: Trigger,
    options: BackupOptions,
) -> Result<BackupPlan, PlanError> {
    if profiles.is_empty() {
        return Err(PlanError::NoProfiles);
    }
    let backup_folder = backup_folder(ctx).map_err(PlanError::BackupFolder)?;
    let (chosen, mut skipped) = select(ctx, profiles);
    let mut jobs = Vec::new();
    for (profile, saves) in chosen {
        match plan_job(ctx, &backup_folder, options, profile, saves) {
            Ok(job) => jobs.push(job),
            Err(problem) => skipped.push(Skipped::new(profile, problem)),
        }
    }
    Ok(BackupPlan {
        trigger,
        jobs,
        skipped,
        unreadable_files: options.unreadable_files,
    })
}

/// The checks of one profile, in this order: handler, missing paths,
/// backup folder, unreadable files, size limit, free space.
fn plan_job(
    ctx: &AppContext,
    backup_folder: &Path,
    options: BackupOptions,
    profile: &Profile,
    saves: &SaveProfile,
) -> Result<BackupJob, ProfileError> {
    let handler = SaveHandler::for_profile(saves).map_err(ProfileError::HandlerMissing)?;
    let paths = match &handler {
        SaveHandler::Generic { paths } => paths,
        SaveHandler::Pcsx2Memcard { card, save_dir } => {
            return crate::pcsx2::plan_backup_job(
                ctx,
                backup_folder,
                profile,
                saves,
                card,
                save_dir,
            );
        }
        SaveHandler::XemuTitle { hdd, title_id } => {
            return crate::xemu::plan_backup_job(ctx, backup_folder, profile, saves, hdd, title_id);
        }
        SaveHandler::YmirBup {
            backup_ram,
            save_id,
        } => {
            return crate::ymir::plan_backup_job(
                ctx,
                backup_folder,
                profile,
                saves,
                backup_ram,
                save_id,
            );
        }
    };

    let missing = missing_paths(paths);
    let present: Vec<PathBuf> = paths
        .iter()
        .filter(|path| !missing.contains(path))
        .cloned()
        .collect();
    if !missing.is_empty() && (present.is_empty() || options.missing_paths == MissingPaths::Fail) {
        return Err(ProfileError::PathsMissing(missing));
    }
    check_overlap(&present, backup_folder)?;

    let sources = plan_sources(&present).map_err(ProfileError::Sources)?;
    if !sources.unreadable.is_empty() && options.unreadable_files == UnreadablePolicy::Fail {
        return Err(ProfileError::Unreadable(sources.unreadable));
    }
    if sources.files.is_empty() {
        return Err(ProfileError::NoFiles);
    }
    let bytes: u64 = sources.files.iter().map(|file| file.size).sum();
    let (settings, profile_dir) = check_limits(ctx, profile, saves, bytes)?;

    Ok(BackupJob {
        profile_id: profile.id,
        profile_name: profile.name.clone(),
        folder: saves.backup_folder.clone(),
        profile_dir,
        handler: SaveHandler::Generic { paths: present },
        settings,
        files: sources.files.len(),
        bytes,
        missing,
        unreadable: sources.unreadable,
    })
}

/// The last checks of every handler: size limit, then free space. Returns
/// the settings of the profile and its backup folder.
pub(crate) fn check_limits(
    ctx: &AppContext,
    profile: &Profile,
    saves: &SaveProfile,
    bytes: u64,
) -> Result<(EffectiveSettings, PathBuf), ProfileError> {
    let settings = effective_settings(&ctx.profiles, profile, &ctx.settings);
    if let SizeLimit::Megabytes(megabytes) = settings.max_source_size {
        let limit = megabytes.saturating_mul(1024 * 1024);
        if bytes > limit {
            return Err(ProfileError::TooBig { bytes, limit });
        }
    }
    let profile_dir = ctx.profile_dir(&saves.backup_folder);
    if settings.check_free_space {
        check_free_space(ctx, &profile_dir, bytes)?;
    }
    Ok((settings, profile_dir))
}

/// What happened to the old backups after a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rotation {
    Done(RotationReport),
    /// `locked_backups.json` could not be read: deleting old backups could
    /// delete a locked one, so none is deleted (3.x reads it as "no lock").
    SkippedLocksUnreadable(String),
    /// The profile folder could not be read.
    Failed(String),
}

/// A backup that was written.
#[derive(Debug, Clone, PartialEq)]
pub struct BackupDone {
    pub written: WrittenBackup,
    pub rotation: Rotation,
    /// `.zip.tmp` files left by an earlier crash and removed now.
    pub stale_removed: Vec<PathBuf>,
}

/// The result of one job of the plan.
#[derive(Debug)]
pub struct JobOutcome {
    pub profile_id: ProfileId,
    pub profile_name: String,
    /// After a cancel, the remaining jobs are not run and end with
    /// [`ArchiveError::Cancelled`].
    pub result: Result<BackupDone, ArchiveError>,
}

/// Runs the jobs of a plan in order. One failing job does not stop the
/// others; a cancel does. Rotation runs only after a backup was written and
/// verified, so a failed or cancelled backup never deletes an old one.
pub fn run_backup(
    ctx: &AppContext,
    plan: &BackupPlan,
    observer: &mut dyn Observer,
) -> Vec<JobOutcome> {
    let mut progress = TotalProgress {
        inner: observer,
        before: 0,
        total: plan.bytes(),
    };
    let mut outcomes = Vec::with_capacity(plan.jobs.len());
    for job in &plan.jobs {
        let result = if progress.is_cancelled() {
            Err(ArchiveError::Cancelled)
        } else {
            run_job(ctx, job, plan.unreadable_files, &mut progress)
        };
        progress.before = progress.before.saturating_add(job.bytes);
        outcomes.push(JobOutcome {
            profile_id: job.profile_id,
            profile_name: job.profile_name.clone(),
            result,
        });
    }
    outcomes
}

fn run_job(
    ctx: &AppContext,
    job: &BackupJob,
    unreadable: UnreadablePolicy,
    observer: &mut dyn Observer,
) -> Result<BackupDone, ArchiveError> {
    let now = free_backup_time(&job.profile_dir, &job.folder, ctx.clock.now());
    let request = BackupRequest {
        profile_name: &job.profile_name,
        folder: &job.folder,
        profile_dir: &job.profile_dir,
        sources: job.handler.paths(),
        compression: job.settings.compression,
        unreadable,
        now: &now,
    };
    let written = match &job.handler {
        SaveHandler::Generic { .. } => write_backup(&request, observer)?,
        SaveHandler::Pcsx2Memcard { card, save_dir } => {
            crate::pcsx2::write_backup(&request, card, save_dir, observer)?
        }
        SaveHandler::XemuTitle { hdd, title_id } => {
            crate::xemu::write_backup(&request, hdd, title_id, observer)?
        }
        SaveHandler::YmirBup {
            backup_ram,
            save_id,
        } => crate::ymir::write_backup(&request, backup_ram, save_id, observer)?,
    };
    let rotation = match &ctx.locked {
        LockedBackups::Unreadable(reason) => Rotation::SkippedLocksUnreadable(reason.clone()),
        LockedBackups::Known(_) => {
            let locked: Vec<PathBuf> = ctx
                .locked
                .of(&job.profile_name)
                .map(PathBuf::from)
                .into_iter()
                .collect();
            match rotate(
                &job.profile_dir,
                job.settings.max_backups,
                &locked,
                Some(&written.path),
                now.time_zone(),
            ) {
                Ok(report) => Rotation::Done(report),
                Err(error) => Rotation::Failed(error.to_string()),
            }
        }
    };
    let stale_removed = remove_stale_temporary_files(&job.profile_dir, STALE_TEMPORARY_AFTER);
    Ok(BackupDone {
        written,
        rotation,
        stale_removed,
    })
}

/// The time that names the backup: `now`, or the first later second whose
/// `Backup_<folder>_<YYYYMMDD_HHMMSS>.zip` (and its `.tmp`) is free. Names
/// count seconds, so two backups of one profile in the same second (two
/// shortcuts, two profiles sharing a backup folder in one Backup All) would
/// get the same name. 3.x wrote the second zip over the first
/// (`core_logic.py` `zipfile.ZipFile(archive_path, 'w')`); here both are kept
/// and the name format does not change. After [`MAX_NAME_SHIFT`] taken
/// seconds `now` is returned and the writer reports the name as taken.
fn free_backup_time(profile_dir: &Path, folder: &FolderName, now: ZonedDateTime) -> ZonedDateTime {
    let mut time = now.clone();
    for _ in 0..MAX_NAME_SHIFT {
        let name = backup_file_name(folder, &time);
        let taken = profile_dir.join(&name).exists()
            || profile_dir
                .join(format!("{name}{TEMPORARY_SUFFIX}"))
                .exists();
        if !taken {
            return time;
        }
        match time.checked_add(Duration::from_secs(1)) {
            Ok(next) => time = next,
            Err(_) => break,
        }
    }
    now
}

/// Turns the progress of one job into the progress of the whole plan.
struct TotalProgress<'a> {
    inner: &'a mut dyn Observer,
    before: u64,
    total: u64,
}

impl Observer for TotalProgress<'_> {
    fn is_cancelled(&self) -> bool {
        self.inner.is_cancelled()
    }

    fn progress(&mut self, done: u64, _total: u64) {
        self.inner
            .progress(self.before.saturating_add(done), self.total);
    }
}
