//! [`AppService`]: the commands the GUI calls. It owns the configuration
//! store, builds an engine context for each job, runs one job at a time,
//! and keeps every write inside the sandbox when there is one.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::ZonedDateTime;
use serde_json::Value;
use ss_archive::{UnreadablePolicy, list_backups, same_file};
use ss_engine::{
    AppContext, BackupOptions, JobOutcome, MissingPaths, ProfileError, ProfileRestore, Programs,
    RestoreJob, Rotation, SaveHandler, Skipped, Trigger, XemuError, list_profile_backups,
    plan_backup, plan_latest_restore, plan_loose_restore, plan_profile_restore, run_backup,
    run_restore, xemu_disk,
};
use ss_log::{Work, count};
use ss_model::{Profile, ProfileId, ProfileKind};
use ss_platform::process::{ProcessList, SystemProcesses};
use ss_store::{ConfigLocation, ConfigStore, Env, FileStatus, LocationKind};

use crate::auto_backup::ConfigStamps;
use crate::error::{
    ServiceError, archive_code, profile_code, profile_details, profile_sizes, restore_failure_code,
    restore_failure_details, unreadable_paths,
};
use crate::events::{EventSink, JobKind, ProgressObserver, ServiceEvent};
use crate::guard::{Sandbox, check};
use crate::icons::IconPlaces;
use crate::library::{
    BackupNotes, read_favorites, read_profile_notes, set_read_only, write_favorite, write_lock,
    write_profile_note,
};
use crate::views::{
    AppInfo, BackupRow, DeleteReport, JobReport, MemberRow, NoteKind, OutcomeNote, OutcomeStatus,
    ProfileOutcome, ProfileRow, RestoreDiskState, RestoreDiskView, RestorePlanView, RestorePreview,
    TargetView,
};

/// How the GUI starts the service.
#[derive(Debug, Clone, Default)]
pub struct ServiceConfig {
    /// `--config-dir`: use this configuration folder.
    pub config_dir: Option<PathBuf>,
    /// Refuse every write outside this folder (see [`Sandbox`]).
    pub sandbox_root: Option<PathBuf>,
}

/// Choices the user made before a backup (the engine stops at the first
/// doubt by default).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackupChoices {
    /// Go on without the save paths that do not exist.
    pub skip_missing: bool,
    /// Go on without the files that cannot be read.
    pub skip_unreadable: bool,
}

/// Which restore to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreRequest {
    /// This zip into this profile (the Restore window, or "Load from ZIP").
    Archive { profile: String, archive: PathBuf },
    /// The newest backup of each profile (a group stands for its members).
    Latest { profiles: Vec<String> },
    /// A zip that belongs to no profile, back to the paths written in its
    /// manifest ("Load from ZIP" with no profile selected).
    Loose { archive: PathBuf },
}

/// `settings.json`: which theme is used on each side. 3.x does not know
/// them, and keeps them when it saves.
const THEME_DARK: &str = "theme_dark";
const THEME_LIGHT: &str = "theme_light";

/// The id of a theme is also the name of its file: a-z, 0-9 and `-`, 40 at
/// most, as `readTheme` of the page (`ui/src/common/themeFile.ts`).
fn is_theme_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// The running programs as the engine asks for them.
struct RunningPrograms(Box<dyn ProcessList>);

impl fmt::Debug for RunningPrograms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunningPrograms").finish_non_exhaustive()
    }
}

impl Programs for RunningPrograms {
    fn any_running(&self, names: &[&str]) -> bool {
        match self.0.running_names() {
            Ok(running) => names.iter().any(|name| running.contains(*name)),
            Err(error) => {
                tracing::debug!("The running programs are not known: {error}");
                false
            }
        }
    }
}

pub struct AppService {
    store: Mutex<ConfigStore>,
    sandbox: Option<Sandbox>,
    /// Whether 3.x is open (see [`AppService::with_old_savestate`]).
    pub(crate) old_savestate: Box<dyn Fn() -> bool + Send + Sync>,
    /// The user went on with 3.x open.
    pub(crate) old_savestate_seen: AtomicBool,
    /// True while a backup or restore runs.
    busy: AtomicBool,
    /// Set by [`AppService::cancel`]; read by the running job.
    cancel: Arc<AtomicBool>,
    /// Where cloud passwords are kept; opened on first use (see
    /// [`AppService::with_secret_store`]).
    pub(crate) secrets: Mutex<Option<Arc<dyn ss_cloud::SecretStore>>>,
    /// Google endpoints and client; `None` = the real Google with the
    /// client of this build (see [`AppService::with_google_setup`]).
    pub(crate) google: Mutex<Option<ss_cloud::google::GoogleSetup>>,
    /// The last listing of the cloud (see [`crate::cloud_compare`]).
    pub(crate) cloud_listing: Mutex<crate::cloud_compare::KeptListing>,
    /// Tells the engine whether xemu runs (see
    /// [`AppService::with_process_list`]).
    programs: Arc<RunningPrograms>,
    /// The computer as the configuration sees it: used when the place or
    /// the content of the configuration is decided again.
    pub(crate) env: Env,
    /// The configuration folder of this run: another one needs a restart
    /// (the instance channel, the log and the window place depend on it).
    pub(crate) started_dir: PathBuf,
    /// "Set Up Again" was chosen and not finished yet.
    pub(crate) setting_up: AtomicBool,
    /// Size and time of the configuration files when they were read.
    config_stamps: Mutex<ConfigStamps>,
}

impl AppService {
    /// Finds and reads the configuration. Writes nothing (except the
    /// `.corrupt-` copy of a broken file, as every SaveState start does).
    ///
    /// # Errors
    /// No configuration folder, or with a sandbox: the sandbox folder does
    /// not exist, or the configuration folder is outside it.
    pub fn open(config: ServiceConfig) -> Result<Self, ServiceError> {
        Self::open_in(
            Env::from_system(config.config_dir),
            config.sandbox_root.as_deref(),
        )
    }

    /// [`AppService::open`] for a given computer: the window passes the
    /// pretended one of its sandbox (see [`crate::sandbox_env`]).
    ///
    /// # Errors
    /// See [`AppService::open`].
    pub fn open_in(env: Env, sandbox_root: Option<&Path>) -> Result<Self, ServiceError> {
        let sandbox = sandbox_root.map(Sandbox::new).transpose()?;
        let location = ConfigLocation::resolve(&env)?;
        check(sandbox.as_ref(), &location.dir)?;
        let stamps = ConfigStamps::read(&location.dir);
        let store = ConfigStore::open(location, &env.default_backup_dir);
        ss_log::set_dir(log_dir(sandbox.as_ref(), &store));
        crate::log::configuration(&store);
        log_problems(&store);
        Ok(Self {
            started_dir: store.location().dir.clone(),
            setting_up: AtomicBool::new(false),
            store: Mutex::new(store),
            sandbox,
            old_savestate: Box::new(crate::safety::old_savestate_runs),
            old_savestate_seen: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            cancel: Arc::new(AtomicBool::new(false)),
            secrets: Mutex::new(None),
            google: Mutex::new(None),
            cloud_listing: Mutex::default(),
            programs: Arc::new(RunningPrograms(Box::new(SystemProcesses::new()))),
            env,
            config_stamps: Mutex::new(stamps),
        })
    }

    /// Uses another list of running programs (tests).
    #[must_use]
    pub fn with_process_list(mut self, processes: impl ProcessList + 'static) -> Self {
        self.programs = Arc::new(RunningPrograms(Box::new(processes)));
        self
    }

    /// Reads `settings.json` and `game_save_profiles.json` again when
    /// another program (the GUI, 3.x) changed them. Returns whether they
    /// were read again. A long-running command line (automatic backup)
    /// calls this.
    pub fn reload_if_changed(&self) -> bool {
        // Held from the look at the files until the new content is in place:
        // a save of the window in between would be lost from memory, and the
        // next save would write the old content back.
        let mut store = self.store();
        let stamps = ConfigStamps::read(&store.location().dir);
        let mut last = self
            .config_stamps
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *last == stamps {
            return false;
        }
        let location = store.location().clone();
        *store = ConfigStore::open(location, &self.env.default_backup_dir);
        *last = stamps;
        tracing::debug!("The configuration files changed: read again");
        true
    }

    /// Reads the configuration in `location` and uses it from now on (the
    /// answers to the questions at the start).
    pub(crate) fn use_location(&self, location: ConfigLocation) -> Result<(), ServiceError> {
        check(self.sandbox(), &location.dir)?;
        let mut store = self.store();
        let stamps = ConfigStamps::read(&location.dir);
        *store = ConfigStore::open(location, &self.env.default_backup_dir);
        *self
            .config_stamps
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = stamps;
        ss_log::set_dir(log_dir(self.sandbox(), &store));
        crate::log::configuration(&store);
        log_problems(&store);
        Ok(())
    }

    /// Lets no backup, restore or cloud transfer start until the guard is
    /// dropped (an update or a restart is about to end this program).
    ///
    /// # Errors
    /// [`ServiceError::Busy`]: one runs now.
    pub fn hold_jobs(&self) -> Result<impl Drop + '_, ServiceError> {
        self.start_job()
    }

    /// A read-only look at the configuration as it was read: what the
    /// command line's `list`, `export-json` and `doctor` print. Writes
    /// nothing.
    pub fn read_config<R>(&self, read: impl FnOnce(&ConfigStore) -> R) -> R {
        read(&self.store())
    }

    pub(crate) fn store(&self) -> MutexGuard<'_, ConfigStore> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of everything a job reads: later changes do not affect it.
    pub(crate) fn context(&self) -> AppContext {
        AppContext::from_store(&self.store()).with_programs(self.programs.clone())
    }

    pub(crate) fn sandbox(&self) -> Option<&Sandbox> {
        self.sandbox.as_ref()
    }

    /// The folder of the configuration in use.
    pub fn config_folder(&self) -> PathBuf {
        self.config_dir()
    }

    pub(crate) fn config_dir(&self) -> PathBuf {
        self.store().location().dir.clone()
    }

    pub fn info(&self) -> AppInfo {
        let store = self.store();
        let settings = store.settings();
        let text = |key: &str, default: &str| {
            settings
                .extra
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or(default)
                .to_string()
        };
        let mut problems = Vec::new();
        for (name, status) in [
            ("settings.json", store.settings_status()),
            ("game_save_profiles.json", store.profiles_status()),
        ] {
            if !matches!(status, FileStatus::Read | FileStatus::Missing) {
                problems.push(format!("{name}: {status:?}"));
            }
        }
        for issue in store.profile_issues() {
            problems.push(format!("game_save_profiles.json: {issue:?}"));
        }
        for note in &store.location().notes {
            problems.push(format!("configuration folder: {note:?}"));
        }
        let theme = match text("theme", "dark").as_str() {
            "light" => "light",
            _ => "dark",
        };
        AppInfo {
            version: env!("CARGO_PKG_VERSION").to_string(),
            config_dir: store.location().dir.display().to_string(),
            config_location: match store.location().kind {
                LocationKind::Explicit => "explicit",
                LocationKind::Portable { .. } => "portable",
                LocationKind::LegacyPortable => "legacyPortable",
                LocationKind::AppData => "appData",
            },
            sandbox_root: self
                .sandbox
                .as_ref()
                .map(|sandbox| sandbox.root().display().to_string()),
            backup_dir: settings.backup_base_dir.display().to_string(),
            theme: theme.to_string(),
            // As they are written: the page looks for them among its themes, and
            // says in the log when one is not there.
            theme_dark: text(THEME_DARK, "dark"),
            theme_light: text(THEME_LIGHT, "light"),
            language: text("language", "auto"),
            show_profile_icons: settings
                .extra
                .get("show_profile_icons")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            problems,
        }
    }

    /// The Home table: groups and profiles outside any group, favorites
    /// first, then by name without case (as 3.x).
    pub fn profiles(&self) -> Vec<ProfileRow> {
        let work = Work::start("reading the list of the profiles and their backups");
        let rows = self.rows(true);
        crate::log::profile_list(&rows, &work);
        rows
    }

    /// The same rows at once, without looking at the backups (count 0, no
    /// date): the window can show them when the disk of the backups is slow.
    pub fn profiles_without_backups(&self) -> Vec<ProfileRow> {
        tracing::info!("Counting the backups is slow: the list is shown without them for now");
        self.rows(false)
    }

    fn rows(&self, with_backups: bool) -> Vec<ProfileRow> {
        let ctx = self.context();
        let dir = self.config_dir();
        let favorites = read_favorites(&dir);
        let notes = read_profile_notes(&dir);
        let mut rows: Vec<ProfileRow> = ctx
            .profiles
            .visible()
            .map(|profile| {
                let mut row = summary_row(&ctx, profile, with_backups);
                row.favorite = favorites.get(&profile.name).copied().unwrap_or(false);
                row.note = notes.get(&profile.name).cloned();
                row
            })
            .collect();
        rows.sort_by_cached_key(|row| (!row.favorite, row.name.to_lowercase()));
        rows
    }

    /// The backups of a profile, newest first, with lock and note.
    ///
    /// # Errors
    /// Unknown profile, a group, or the backup folder cannot be read.
    pub fn backups(&self, profile: &str) -> Result<Vec<BackupRow>, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let notes = BackupNotes::read(&self.config_dir());
        Ok(list_profile_backups(&ctx, id)?
            .into_iter()
            .map(|backup| BackupRow {
                path: backup.file.path.display().to_string(),
                file_name: backup.file.file_name.clone(),
                time: backup.file.time.to_string(),
                size: backup.file.size,
                locked: backup.locked,
                note: notes.of(&backup.file.path).map(str::to_string),
            })
            .collect())
    }

    /// Stars or un-stars a profile or group.
    ///
    /// # Errors
    /// Unknown profile, outside the sandbox, or the file cannot be written.
    pub fn set_favorite(&self, profile: &str, favorite: bool) -> Result<(), ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let name = name_of(&ctx, id);
        self.before_change(&self.store())?;
        let dir = self.config_dir();
        write_favorite(&dir, &name, favorite)?;
        tracing::info!(
            "'{name}' {} the favorites",
            if favorite { "added to" } else { "removed from" }
        );
        Ok(())
    }

    /// Saves the note of a profile or group; an empty text removes it.
    ///
    /// # Errors
    /// Unknown profile, outside the sandbox, or the notes file is broken
    /// or cannot be written.
    pub fn set_note(&self, profile: &str, text: &str) -> Result<(), ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        self.before_change(&self.store())?;
        let dir = self.config_dir();
        let name = name_of(&ctx, id);
        write_profile_note(&dir, &name, text)?;
        // The text is of the user: only how long it is.
        match text.trim().chars().count() {
            0 => tracing::info!("Note of '{name}' removed"),
            length => tracing::info!("Note of '{name}' saved ({length} characters)"),
        }
        Ok(())
    }

    /// Locks `archive` (a backup of `profile`), or unlocks the profile.
    ///
    /// # Errors
    /// Unknown profile, `archive` is not one of its backups, outside the
    /// sandbox, or a file cannot be written.
    pub fn set_lock(&self, profile: &str, archive: Option<&Path>) -> Result<(), ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        self.before_change(&self.store())?;
        let dir = self.config_dir();
        let archive = match archive {
            Some(archive) => Some(own_backup(&ctx, id, archive)?),
            None => None,
        };
        if let Some(archive) = &archive {
            check(self.sandbox.as_ref(), archive)?;
        }
        let name = name_of(&ctx, id);
        write_lock(&dir, &name, archive.as_deref())?;
        if let Some(archive) = &archive {
            tracing::info!("Backup of '{name}' locked: {}", archive.display());
        } else {
            tracing::info!("No backup of '{name}' is locked any more");
        }
        Ok(())
    }

    /// Deletes backups of a profile (Manage Backups). Locked backups are
    /// kept; every path must be a backup of this profile.
    ///
    /// # Errors
    /// Unknown profile, a path that is not one of its backups (nothing is
    /// deleted then), or outside the sandbox.
    pub fn delete_backups(
        &self,
        profile: &str,
        archives: &[PathBuf],
    ) -> Result<DeleteReport, ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        let listed = list_profile_backups(&ctx, id)?;
        let mut chosen = Vec::new();
        for archive in archives {
            let backup = listed
                .iter()
                .find(|backup| same_file(&backup.file.path, archive))
                .ok_or_else(|| ServiceError::NotABackupOfProfile(archive.clone()))?;
            check(self.sandbox.as_ref(), &backup.file.path)?;
            chosen.push(backup);
        }
        let mut report = DeleteReport::default();
        for backup in chosen {
            let path = &backup.file.path;
            if backup.locked {
                report.kept_locked.push(path.display().to_string());
                continue;
            }
            // A zip made read-only by hand (or by an old lock) is deleted too,
            // as the 3.x Delete button does.
            let _ = set_read_only(path, false);
            match std::fs::remove_file(path) {
                Ok(()) => report.deleted.push(path.display().to_string()),
                Err(error) => report
                    .failed
                    .push((path.display().to_string(), error.to_string())),
            }
        }
        crate::log::backups_deleted(&name_of(&ctx, id), &report);
        Ok(report)
    }

    /// Saves the side in use, `dark` or `light` (the sun/moon button), and
    /// with `id` also the theme of that side (the settings). `theme` stays
    /// one of the two values 3.x knows.
    ///
    /// # Errors
    /// An `id` that is not one, outside the sandbox, or `settings.json`
    /// cannot be saved.
    pub fn set_theme(&self, theme: &str, id: Option<&str>) -> Result<(), ServiceError> {
        let (theme, key) = if theme == "light" {
            ("light", THEME_LIGHT)
        } else {
            ("dark", THEME_DARK)
        };
        if id.is_some_and(|id| !is_theme_id(id)) {
            return Err(ServiceError::InvalidValue("theme"));
        }
        let mut store = self.store();
        self.before_change(&store)?;
        // The mirror of settings.json goes into the backup folder.
        check(self.sandbox.as_ref(), &store.settings().backup_base_dir)?;
        store.update_settings(&ZonedDateTime::now(), |settings| {
            settings
                .extra
                .insert("theme".to_string(), Value::String(theme.to_string()));
            if let Some(id) = id {
                settings
                    .extra
                    .insert(key.to_string(), Value::String(id.to_string()));
            }
        })?;
        Ok(())
    }

    /// The folder "Open Backup Folder" shows: the profile's backups when it
    /// has a folder, else the whole backup folder.
    pub fn backup_folder(&self, profile: Option<&str>) -> PathBuf {
        let ctx = self.context();
        let profile_dir = profile
            .and_then(|profile| profile_id(&ctx, profile).ok())
            .and_then(|id| ctx.profiles.get(id))
            .and_then(Profile::as_saves)
            .map(|saves| ctx.profile_dir(&saves.backup_folder))
            .filter(|dir| dir.is_dir());
        profile_dir.unwrap_or_else(|| ctx.settings.backup_base_dir.clone())
    }

    /// The folder a double click on a profile opens: its first save path
    /// that exists (the folder around it, for a file).
    pub fn save_folder(&self, profile: &str) -> Option<PathBuf> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile).ok()?;
        let saves = ctx.profiles.get(id)?.as_saves()?;
        saves.source.paths().into_iter().find_map(|path| {
            if path.is_dir() {
                Some(path.clone())
            } else if path.is_file() {
                path.parent().map(Path::to_path_buf)
            } else {
                None
            }
        })
    }

    /// Asks the running job to stop after the current file.
    pub fn cancel(&self) {
        if self.is_busy() {
            tracing::info!("Asked to stop what is running");
        }
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Set by [`AppService::cancel`] for the running job.
    pub(crate) fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }

    /// The same flag, shared (the cloud transfer holds a copy).
    pub(crate) fn cancel_arc(&self) -> &Arc<AtomicBool> {
        &self.cancel
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    pub(crate) fn start_job(&self) -> Result<JobGuard<'_>, ServiceError> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err(ServiceError::Busy);
        }
        self.cancel.store(false, Ordering::Relaxed);
        Ok(JobGuard(&self.busy))
    }

    /// Backs up profiles (a group backs up its members), or every profile
    /// with `all` (Backup All). The same plan and run as every other
    /// trigger.
    ///
    /// # Errors
    /// Busy, unknown profile, the backup folder is unusable or outside the
    /// sandbox. Problems with single profiles are in the report.
    pub fn backup(
        &self,
        profiles: &[String],
        all: bool,
        choices: BackupChoices,
        sink: &dyn EventSink,
    ) -> Result<JobReport, ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        check(self.sandbox.as_ref(), &ctx.settings.backup_base_dir)?;
        let ids: Vec<ProfileId> = if all {
            ctx.profiles
                .profiles
                .iter()
                .filter(|profile| profile.as_saves().is_some())
                .map(|profile| profile.id)
                .collect()
        } else {
            profiles
                .iter()
                .map(|profile| profile_id(&ctx, profile))
                .collect::<Result<_, _>>()?
        };
        let trigger = match ids.as_slice() {
            _ if all => Trigger::BackupAll,
            [one]
                if ctx
                    .profiles
                    .get(*one)
                    .is_some_and(|p| p.as_group().is_some()) =>
            {
                Trigger::Group
            }
            [_] => Trigger::Button,
            _ => Trigger::Selected,
        };
        let options = BackupOptions {
            missing_paths: if choices.skip_missing {
                MissingPaths::Skip
            } else {
                MissingPaths::Fail
            },
            unreadable_files: if choices.skip_unreadable {
                UnreadablePolicy::Skip
            } else {
                UnreadablePolicy::Fail
            },
        };
        self.run_backup_plan(&ctx, &ids, trigger, options, sink)
    }

    /// One automatic backup (`ss-scheduler`): the same plan and run as
    /// every other trigger, with the default choices (stop at missing paths
    /// or unreadable files: an incomplete backup would push a complete one
    /// out of the rotation). Unlike the Backup button it never creates the
    /// backup folder: nobody is there to notice a backup going to the wrong
    /// disk.
    ///
    /// # Errors
    /// Busy, unknown profile, no backup folder, outside the sandbox.
    pub fn auto_backup(
        &self,
        profile: ProfileId,
        sink: &dyn EventSink,
    ) -> Result<JobReport, ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        let root = &ctx.settings.backup_base_dir;
        check(self.sandbox.as_ref(), root)?;
        if !root.is_dir() {
            return Err(ServiceError::BackupFolderMissing(root.clone()));
        }
        if ctx.profiles.get(profile).is_none() {
            return Err(ServiceError::UnknownProfile(profile.to_string()));
        }
        self.run_backup_plan(
            &ctx,
            &[profile],
            Trigger::AutoBackup,
            BackupOptions::default(),
            sink,
        )
    }

    pub(crate) fn run_backup_plan(
        &self,
        ctx: &AppContext,
        ids: &[ProfileId],
        trigger: Trigger,
        options: BackupOptions,
        sink: &dyn EventSink,
    ) -> Result<JobReport, ServiceError> {
        let work = Work::start(format!("backup, {} to check", count(ids.len(), "profile")));
        let plan = plan_backup(ctx, ids, trigger, options)?;
        crate::log::backup_starts(&plan);
        sink.emit(ServiceEvent::JobStarted {
            kind: JobKind::Backup,
            profiles: plan
                .jobs
                .iter()
                .map(|job| job.profile_name.clone())
                .collect(),
            bytes: plan.bytes(),
        });

        let mut results: Vec<ProfileOutcome> = plan.skipped.iter().map(skipped_outcome).collect();
        let mut observer = ProgressObserver::new(JobKind::Backup, sink, self.cancel.clone());
        let outcomes = run_backup(ctx, &plan, &mut observer);
        let cancelled = self.cancel.load(Ordering::Relaxed);
        for (outcome, job) in outcomes.into_iter().zip(&plan.jobs) {
            let ok = outcome.result.is_ok();
            let mut result = backup_outcome(ctx, outcome);
            if ok {
                result.max_backups = Some(job.settings.max_backups);
            }
            sink.emit(ServiceEvent::ProfileFinished {
                kind: JobKind::Backup,
                profile: result.profile.clone(),
                ok,
            });
            results.push(result);
        }
        sink.emit(ServiceEvent::JobFinished {
            kind: JobKind::Backup,
        });
        let report = JobReport { results, cancelled };
        crate::log::job_done("Backup", &report, &work);
        Ok(report)
    }

    /// Checks a restore and tells what it would replace. Writes nothing.
    ///
    /// # Errors
    /// Unknown profile; for [`RestoreRequest::Archive`] also every check
    /// of the archive and the profile.
    pub fn preview_restore(
        &self,
        request: &RestoreRequest,
    ) -> Result<RestorePreview, ServiceError> {
        let ctx = self.context();
        let (restores, skipped) = plan_request(&ctx, request)?;
        Ok(RestorePreview {
            restores: restores.iter().map(plan_view).collect(),
            skipped: skipped.iter().map(skipped_outcome).collect(),
        })
    }

    /// The disk image a restore of this profile writes into, for the
    /// Restore window: which one, and whether it can be used now. `None`
    /// for every profile that is not of xemu. Writes nothing.
    ///
    /// # Errors
    /// The profile does not exist.
    pub fn restore_disk(&self, profile: &str) -> Result<Option<RestoreDiskView>, ServiceError> {
        let ctx = self.context();
        let id = profile_id(&ctx, profile)?;
        Ok(xemu_disk(&ctx, id).map(|disk| RestoreDiskView {
            path: disk.path.display().to_string(),
            state: match &disk.problem {
                None => RestoreDiskState::Ready,
                Some(ProfileError::PathsMissing(_)) => RestoreDiskState::Missing,
                Some(ProfileError::Xemu(XemuError::Running)) => RestoreDiskState::XemuRunning,
                Some(_) => RestoreDiskState::Unusable,
            },
            code: disk.problem.map(|problem| {
                tracing::info!("The xemu disk cannot be used now: {problem}");
                profile_code(&problem)
            }),
        }))
    }

    /// Runs a restore. Every destination must be inside the sandbox, when
    /// there is one; otherwise nothing is restored.
    ///
    /// # Errors
    /// Busy, unknown profile, a destination outside the sandbox; for
    /// [`RestoreRequest::Archive`] also the archive checks.
    pub fn restore(
        &self,
        request: &RestoreRequest,
        sink: &dyn EventSink,
    ) -> Result<JobReport, ServiceError> {
        let _job = self.start_job()?;
        let ctx = self.context();
        let work = Work::start("restore");
        let (restores, skipped) = plan_request(&ctx, request)?;
        crate::log::restore_starts(request, &restores);
        for restore in &restores {
            for destination in restore.plan.destinations() {
                check(self.sandbox.as_ref(), &destination.path)?;
            }
        }
        sink.emit(ServiceEvent::JobStarted {
            kind: JobKind::Restore,
            profiles: restores.iter().map(|r| r.profile_name.clone()).collect(),
            bytes: restores.iter().map(|r| r.plan.bytes()).sum(),
        });
        let mut results: Vec<ProfileOutcome> = skipped.iter().map(skipped_outcome).collect();
        let mut cancelled = false;
        for restore in restores {
            if self.cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break;
            }
            let profile = restore.profile_name.clone();
            let archive = restore.plan.archive_path().display().to_string();
            let _one = Work::start(format!("'{profile}'"));
            let mut observer = ProgressObserver::new(JobKind::Restore, sink, self.cancel.clone());
            let result = match run_restore(restore, &mut observer) {
                Ok(report) => {
                    let mut done = ProfileOutcome::new(profile, OutcomeStatus::Done);
                    done.archive = Some(archive);
                    done.files = Some(report.files);
                    done.bytes = Some(report.bytes);
                    done.notes = report
                        .leftovers
                        .iter()
                        .map(|path| {
                            OutcomeNote::new(
                                NoteKind::OldSavesNotDeleted,
                                Some(path),
                                "old saves not deleted",
                            )
                        })
                        .collect();
                    done
                }
                Err(error) => {
                    let mut failed = ProfileOutcome::new(profile, OutcomeStatus::Failed);
                    failed.code = Some(restore_failure_code(&error));
                    failed.details = restore_failure_details(&error);
                    failed.message = Some(error.to_string());
                    failed.archive = Some(archive);
                    failed
                }
            };
            sink.emit(ServiceEvent::ProfileFinished {
                kind: JobKind::Restore,
                profile: result.profile.clone(),
                ok: result.status == OutcomeStatus::Done,
            });
            results.push(result);
        }
        sink.emit(ServiceEvent::JobFinished {
            kind: JobKind::Restore,
        });
        let report = JobReport { results, cancelled };
        crate::log::job_done("Restore", &report, &work);
        Ok(report)
    }
}

/// Where this configuration keeps its log. The 3.x folder without a pointer
/// is only read, so it gets none.
fn log_dir(sandbox: Option<&Sandbox>, store: &ConfigStore) -> Option<PathBuf> {
    let location = store.location();
    (!location.kind.is_read_only())
        .then(|| crate::log::log_dir(sandbox, &location.dir))
        .flatten()
}

/// What was wrong in the configuration just read.
fn log_problems(store: &ConfigStore) {
    for (name, status) in [
        ("settings.json", store.settings_status()),
        ("game_save_profiles.json", store.profiles_status()),
    ] {
        match status {
            FileStatus::Read | FileStatus::Missing => {}
            status => tracing::error!("{name} cannot be used: {status:?}"),
        }
    }
    for invalid in store.invalid_settings() {
        tracing::warn!(
            "settings.json: {} has an unusable value, the default is used",
            invalid.field
        );
    }
    for issue in store.profile_issues() {
        if issue.severity() == ss_model::Severity::Info {
            tracing::debug!("game_save_profiles.json: {issue:?}");
        } else {
            tracing::warn!("game_save_profiles.json: {issue:?}");
        }
    }
    for note in &store.location().notes {
        tracing::warn!("Configuration folder: {note:?}");
    }
}

/// Clears the busy flag when the job ends, also on an early return.
pub(crate) struct JobGuard<'a>(&'a AtomicBool);

impl Drop for JobGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) fn profile_id(ctx: &AppContext, text: &str) -> Result<ProfileId, ServiceError> {
    ProfileId::parse(text)
        .filter(|id| ctx.profiles.get(*id).is_some())
        .ok_or_else(|| ServiceError::UnknownProfile(text.to_string()))
}

pub(crate) fn name_of(ctx: &AppContext, id: ProfileId) -> String {
    ctx.profiles
        .get(id)
        .map_or_else(String::new, |profile| profile.name.clone())
}

/// The listed backup of `id` that is the same file as `archive`.
fn own_backup(ctx: &AppContext, id: ProfileId, archive: &Path) -> Result<PathBuf, ServiceError> {
    list_profile_backups(ctx, id)?
        .into_iter()
        .find(|backup| same_file(&backup.file.path, archive))
        .map(|backup| backup.file.path)
        .ok_or_else(|| ServiceError::NotABackupOfProfile(archive.to_path_buf()))
}

fn unsupported(profile: &Profile) -> Option<String> {
    match &profile.kind {
        ProfileKind::Saves(saves) => SaveHandler::for_profile(saves)
            .err()
            .map(|missing| missing.as_str().to_string()),
        ProfileKind::Group(_) => None,
    }
}

/// Count and newest backup of a profile or of all the members of a group;
/// nothing is read of them without `with_backups`.
fn summary_row(ctx: &AppContext, profile: &Profile, with_backups: bool) -> ProfileRow {
    let (members, sources): (Vec<MemberRow>, Vec<&Profile>) = if profile.as_group().is_some() {
        let members = ctx.profiles.members_of(profile);
        (
            members
                .iter()
                .map(|member| MemberRow {
                    id: member.id.to_string(),
                    name: member.name.clone(),
                    unsupported: unsupported(member),
                })
                .collect(),
            members,
        )
    } else {
        (Vec::new(), vec![profile])
    };
    let mut backup_count = 0;
    let mut newest = None;
    let mut list_error = None;
    let time_zone = ctx.clock.now().time_zone().clone();
    for source in sources.into_iter().filter(|_| with_backups) {
        let Some(saves) = source.as_saves() else {
            continue;
        };
        let folder = ctx.profile_dir(&saves.backup_folder);
        match list_backups(&folder, &time_zone) {
            Ok(files) => {
                backup_count += files.len();
                if let Some(first) = files.first() {
                    newest = newest.max(Some(first.time));
                }
            }
            Err(error) => list_error = Some(format!("{}: {error}", folder.display())),
        }
    }
    ProfileRow {
        id: profile.id.to_string(),
        name: profile.name.clone(),
        is_group: profile.as_group().is_some(),
        favorite: false,
        note: None,
        icon: IconPlaces::of(profile).key(),
        backup_count,
        last_backup: newest.map(|time| time.to_string()),
        members,
        unsupported: unsupported(profile),
        list_error,
    }
}

fn skipped_outcome(skipped: &Skipped) -> ProfileOutcome {
    let name = skipped
        .profile_name
        .clone()
        .unwrap_or_else(|| skipped.profile_id.to_string());
    let mut outcome = ProfileOutcome::new(name, OutcomeStatus::Skipped);
    outcome.code = Some(profile_code(&skipped.problem));
    outcome.message = Some(skipped.problem.to_string());
    outcome.details = profile_details(&skipped.problem);
    outcome.sizes = profile_sizes(&skipped.problem);
    outcome
}

fn backup_outcome(ctx: &AppContext, outcome: JobOutcome) -> ProfileOutcome {
    match outcome.result {
        Ok(done) => {
            let mut result = ProfileOutcome::new(outcome.profile_name, OutcomeStatus::Done);
            result.archive = Some(done.written.path.display().to_string());
            result.bytes = Some(done.written.bytes);
            result.files = Some(done.written.manifest.files.len());
            result.kept = list_profile_backups(ctx, outcome.profile_id)
                .ok()
                .map(|backups| backups.len());
            for file in &done.written.skipped {
                result.notes.push(OutcomeNote::new(
                    NoteKind::FileLeftOut,
                    Some(&file.path),
                    format!("left out, unreadable ({})", file.error),
                ));
            }
            match done.rotation {
                Rotation::Done(report) => {
                    result.rotated = report
                        .deleted
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect();
                    for (path, error) in &report.failed {
                        result.notes.push(OutcomeNote::new(
                            NoteKind::OldBackupNotDeleted,
                            Some(path),
                            format!("old backup not deleted ({error})"),
                        ));
                    }
                }
                Rotation::SkippedLocksUnreadable(reason) => result.notes.push(OutcomeNote::new(
                    NoteKind::OldBackupsKept,
                    None,
                    format!("old backups kept: locked_backups.json cannot be read ({reason})"),
                )),
                Rotation::Failed(reason) => {
                    result.notes.push(OutcomeNote::new(
                        NoteKind::OldBackupsKept,
                        None,
                        format!("old backups kept: {reason}"),
                    ));
                }
            }
            result
        }
        Err(error) => {
            let mut result = ProfileOutcome::new(outcome.profile_name, OutcomeStatus::Failed);
            result.code = Some(archive_code(&error));
            result.message = Some(error.to_string());
            if let ss_archive::ArchiveError::Unreadable(files) = &error {
                result.details = unreadable_paths(files);
            }
            result
        }
    }
}

fn plan_request(
    ctx: &AppContext,
    request: &RestoreRequest,
) -> Result<(Vec<ProfileRestore>, Vec<Skipped>), ServiceError> {
    match request {
        RestoreRequest::Archive { profile, archive } => {
            let id = profile_id(ctx, profile)?;
            let restore = plan_profile_restore(ctx, id, archive)?;
            Ok((vec![restore], Vec::new()))
        }
        RestoreRequest::Latest { profiles } => {
            let ids = profiles
                .iter()
                .map(|profile| profile_id(ctx, profile))
                .collect::<Result<Vec<_>, _>>()?;
            if ids.is_empty() {
                return Err(ProfileError::EmptyGroup.into());
            }
            let plan = plan_latest_restore(ctx, &ids);
            Ok((plan.restores, plan.skipped))
        }
        RestoreRequest::Loose { archive } => {
            Ok((vec![plan_loose_restore(ctx, archive)?], Vec::new()))
        }
    }
}

fn plan_view(restore: &ProfileRestore) -> RestorePlanView {
    RestorePlanView {
        profile: restore.profile_name.clone(),
        archive: restore.plan.archive_path().display().to_string(),
        files: restore.plan.files(),
        bytes: restore.plan.bytes(),
        targets: restore
            .plan
            .destinations()
            .into_iter()
            .map(|destination| TargetView {
                destination: destination.path.display().to_string(),
                files: destination.files,
                replaced: destination.replaced,
            })
            .collect(),
        xemu: matches!(restore.plan, RestoreJob::Xemu(_)),
        other_profile: restore
            .warnings
            .iter()
            .map(|warning| match warning {
                ss_engine::RestoreWarning::OtherProfile { archive_profile } => {
                    archive_profile.clone()
                }
            })
            .next(),
    }
}
