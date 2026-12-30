//! Automatic backup and the cloud sync timing (`ss-scheduler`), hosted by
//! the service: every automatic backup and upload is a normal service job
//! (one at a time, the same events, the same sandbox checks). The GUI and
//! `savestate-cli auto-backup run` both use [`AppService::run_auto_backup`].

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use serde::Serialize;
use ss_cloud::{CLOUD_SETTINGS_FILE_NAME, read_cloud_settings};
use ss_engine::list_profile_backups;
use ss_model::{FolderName, PROFILES_FILE_NAME, ProfileId, SETTINGS_FILE_NAME, effective_settings};
use ss_platform::process::SystemProcesses;
use ss_scheduler::{
    BackupOutcome, CloudFailure, CloudOutcome, CloudTiming, Host, MissingRecord, NoFeed,
    NoSchedulerEvents, NotifyFeed, Scheduler, SchedulerSink, Signal, Snapshot, StatusView,
    SystemClock, Tuning,
};

use crate::cloud::{CloudDirection, CloudSyncView};
use crate::error::ServiceError;
use crate::events::EventSink;
use crate::guard::check;
use crate::icons::IconPlaces;
use crate::service::AppService;
use crate::views::OutcomeStatus;

/// Held while automatic backup runs: a second runner on the same
/// configuration (the GUI and a command line) would make every backup
/// twice. Released when dropped (and by the system if the program dies).
#[derive(Debug)]
pub struct AutoBackupLock {
    _file: File,
    path: PathBuf,
}

impl AutoBackupLock {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The lock file in the configuration folder.
pub const AUTO_BACKUP_LOCK_FILE_NAME: &str = "auto_backup.lock";

/// Size and time of the configuration files, to notice changes made by
/// another program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigStamps(Vec<Option<(u64, SystemTime)>>);

impl ConfigStamps {
    pub(crate) fn read(dir: &Path) -> Self {
        Self(
            [SETTINGS_FILE_NAME, PROFILES_FILE_NAME]
                .iter()
                .map(|name| {
                    fs::metadata(dir.join(name))
                        .ok()
                        .and_then(|m| m.modified().ok().map(|t| (m.len(), t)))
                })
                .collect(),
        )
    }
}

/// The service as the scheduler's [`Host`]. `jobs` receives the events of
/// the backups and uploads it runs (progress, finished).
pub struct ServiceHost<'a> {
    service: &'a AppService,
    jobs: &'a dyn EventSink,
}

impl<'a> ServiceHost<'a> {
    pub fn new(service: &'a AppService, jobs: &'a dyn EventSink) -> Self {
        Self { service, jobs }
    }
}

impl Host for ServiceHost<'_> {
    fn snapshot(&self) -> Snapshot {
        self.service.reload_if_changed();
        self.service.auto_backup_snapshot()
    }

    fn backup(&self, profile: ProfileId) -> BackupOutcome {
        match self.service.auto_backup(profile, self.jobs) {
            Ok(report) => {
                let Some(result) = report.results.into_iter().next() else {
                    return not_done("noFiles", "nothing was backed up".to_owned(), false);
                };
                match (result.status, result.archive) {
                    (OutcomeStatus::Done, Some(archive)) => BackupOutcome::Done {
                        archive: PathBuf::from(archive),
                    },
                    _ => not_done(
                        result.code.unwrap_or("archive"),
                        result.message.unwrap_or_default(),
                        false,
                    ),
                }
            }
            Err(ServiceError::Busy) => BackupOutcome::Busy,
            Err(error @ ServiceError::BackupFolderMissing(_)) => {
                not_done(error.code(), error.to_string(), true)
            }
            Err(error) => not_done(error.code(), error.to_string(), false),
        }
    }

    fn upload_latest(&self, folders: &[FolderName]) -> CloudOutcome {
        let names: Vec<String> = folders.iter().map(|f| f.as_str().to_owned()).collect();
        cloud_outcome(self.service.cloud_sync(
            CloudDirection::UploadLatest,
            Some(&names),
            self.jobs,
        ))
    }

    fn sync(&self) -> CloudOutcome {
        cloud_outcome(
            self.service
                .cloud_sync(CloudDirection::Upload, None, self.jobs),
        )
    }

    fn missing(&self) -> Vec<MissingRecord> {
        self.service.missing_saves()
    }

    fn keep_missing(&self, records: &[MissingRecord]) {
        self.service.keep_missing_saves(records);
    }
}

fn not_done(code: &'static str, message: String, retry: bool) -> BackupOutcome {
    BackupOutcome::NotDone {
        code,
        message,
        retry,
    }
}

/// Codes of cloud problems that only the user can solve (settings,
/// sign-in, password, certificate, link to a game): trying again would fail the same way.
const NEEDS_SETUP: [&str; 15] = [
    "cloudNotConfigured",
    "cloudNotAvailable",
    "cloudNoGoogleClient",
    "cloudLoginNeeded",
    "cloudLoginFailed",
    "cloudAuth",
    "cloudForbidden",
    "cloudNotLinked",
    "cloudCertificate",
    "cloudMissingPassword",
    "cloudKeychain",
    "cloudSettings",
    "invalidValue",
    "outsideSandbox",
    "unknownProfile",
];

fn cloud_outcome(result: Result<CloudSyncView, ServiceError>) -> CloudOutcome {
    match result {
        Ok(view) if view.cancelled => CloudOutcome::Failed {
            code: "cancelled",
            message: "the upload was cancelled".to_owned(),
        },
        Ok(view) => CloudOutcome::Done {
            uploaded: view.uploaded,
            failed: view
                .failed
                .into_iter()
                .map(|f| CloudFailure {
                    folder: f.folder,
                    code: f.code,
                    message: f.message,
                })
                .collect(),
        },
        Err(ServiceError::Busy) => CloudOutcome::Busy,
        Err(error) if NEEDS_SETUP.contains(&error.code()) => CloudOutcome::NeedsSetup {
            code: error.code(),
            message: error.to_string(),
        },
        Err(error) => CloudOutcome::Failed {
            code: error.code(),
            message: error.to_string(),
        },
    }
}

/// Why SaveState keeps running after its window is closed (3.x
/// `closeEvent`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundView {
    /// "Minimize to tray on close" is on.
    pub minimize_to_tray: bool,
    /// Names of the profiles with automatic backup on.
    pub auto_backup: Vec<String>,
    /// The periodic cloud sync is on.
    pub periodic_sync: bool,
}

impl BackgroundView {
    /// Closing the window hides it instead of ending the program.
    pub fn keeps_running(&self) -> bool {
        self.minimize_to_tray || self.periodic_sync || !self.auto_backup.is_empty()
    }
}

/// What a notification says about a profile besides the result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeProfile {
    pub id: String,
    pub name: String,
    /// See `ProfileRow::icon`.
    pub icon: Option<String>,
    /// Its backup folder (`None` for a group): the cloud events name it.
    pub folder: Option<String>,
    /// Backups now on disk (`None` for a group, or an unreadable folder).
    pub kept: Option<usize>,
    pub max_backups: u32,
}

impl AppService {
    /// The profile or group called `name`, for a notification about it.
    pub fn notice_profile(&self, name: &str) -> Option<NoticeProfile> {
        let ctx = self.context();
        let profile = ctx.profiles.find_by_name(name)?;
        let saves = profile.as_saves();
        Some(NoticeProfile {
            id: profile.id.to_string(),
            name: profile.name.clone(),
            icon: IconPlaces::of(profile).key(),
            folder: saves.map(|saves| saves.backup_folder.as_str().to_owned()),
            kept: saves
                .and_then(|_| list_profile_backups(&ctx, profile.id).ok())
                .map(|backups| backups.len()),
            max_backups: effective_settings(&ctx.profiles, profile, &ctx.settings).max_backups,
        })
    }

    /// What needs SaveState to keep running without its window.
    pub fn background(&self) -> BackgroundView {
        let snapshot = self.auto_backup_snapshot();
        BackgroundView {
            minimize_to_tray: self.minimize_to_tray(),
            auto_backup: snapshot
                .profiles
                .profiles
                .iter()
                .filter(|profile| {
                    profile
                        .as_saves()
                        .and_then(|saves| saves.auto_backup.as_ref())
                        .is_some_and(|auto| auto.enabled)
                })
                .map(|profile| profile.name.clone())
                .collect(),
            periodic_sync: snapshot.cloud.periodic,
        }
    }

    /// The profiles, backup folder and cloud timing the scheduler works
    /// on. `cloud_settings.json` is only read here (a broken or missing
    /// file means "no automatic sync").
    pub fn auto_backup_snapshot(&self) -> Snapshot {
        let store = self.store();
        let config_dir = store.location().dir.clone();
        let snapshot = Snapshot {
            profiles: store.profiles().clone(),
            backup_root: store.settings().backup_base_dir.clone(),
            cloud: CloudTiming::default(),
        };
        drop(store);
        let cloud = fs::read_to_string(config_dir.join(CLOUD_SETTINGS_FILE_NAME))
            .ok()
            .and_then(|text| read_cloud_settings(&text).ok())
            .map_or_default(|loaded| CloudTiming {
                startup_sync: loaded.settings.auto_sync_on_startup,
                periodic: loaded.settings.auto_sync_enabled,
                interval_hours: loaded.settings.auto_sync_interval_hours,
            });
        Snapshot { cloud, ..snapshot }
    }

    /// Takes the automatic backup lock of this configuration.
    ///
    /// # Errors
    /// Outside the sandbox, the lock file cannot be made, or another
    /// automatic backup holds it.
    pub fn lock_auto_backup(&self) -> Result<AutoBackupLock, ServiceError> {
        let dir = self.store().location().dir.clone();
        check(self.sandbox(), &dir)?;
        let path = dir.join(AUTO_BACKUP_LOCK_FILE_NAME);
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|source| ServiceError::Io {
                path: path.clone(),
                source,
            })?;
        match file.try_lock() {
            Ok(()) => Ok(AutoBackupLock { _file: file, path }),
            Err(std::fs::TryLockError::WouldBlock) => Err(ServiceError::AutoBackupRunning(path)),
            Err(std::fs::TryLockError::Error(source)) => Err(ServiceError::Io { path, source }),
        }
    }

    /// What automatic backup would do, and when: reads the process list
    /// and looks at every watched save folder. Runs nothing, writes
    /// nothing.
    pub fn auto_backup_status(&self) -> StatusView {
        let mut scheduler = Scheduler::new(
            Arc::new(SystemClock::new()),
            Box::new(SystemProcesses::new()),
            Box::new(NoFeed),
            Tuning::default(),
        );
        let host = ServiceHost::new(self, &crate::events::NoEvents);
        scheduler.preview(&host, &NoSchedulerEvents)
    }

    /// Runs automatic backup and the cloud sync timing until `signal` is
    /// stopped. `events`: what the scheduler decides; `jobs`: progress of
    /// the backups and uploads it runs. [`AppService::cancel`] stops a
    /// running job.
    ///
    /// # Errors
    /// Another automatic backup runs on this configuration, or the lock
    /// file cannot be made.
    pub fn run_auto_backup(
        &self,
        signal: &Signal,
        events: &dyn SchedulerSink,
        jobs: &dyn EventSink,
    ) -> Result<(), ServiceError> {
        let _lock = self.lock_auto_backup()?;
        let mut scheduler = Scheduler::new(
            Arc::new(SystemClock::new()),
            Box::new(SystemProcesses::new()),
            Box::new(NotifyFeed::new(signal.waker())),
            Tuning::default(),
        );
        let host = ServiceHost::new(self, jobs);
        ss_scheduler::run(
            &mut scheduler,
            &host,
            &crate::log::LoggedScheduler(events),
            signal,
        );
        Ok(())
    }
}
