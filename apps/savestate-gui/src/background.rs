//! Automatic backup in the window program: one thread runs the scheduler of
//! `ss-service` from the moment the list is on screen until SaveState ends.
//! It holds `auto_backup.lock`; when another SaveState has it (the command
//! line), this one says so and tries again until the lock is free.
//!
//! What the scheduler does becomes notifications and `auto-backup` events
//! for the page (list, status line, log).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use ss_service::{
    AppService, ErrorView, EventSink, JobKind, MissingKind, MissingSaves, SchedulerEvent,
    SchedulerSink, ServiceError, ServiceEvent, Signal,
};
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;
use crate::toast::{self, CloudState, Game, MissingProfile, Notice, Problem};

/// Another SaveState holds the lock: look again this often.
const LOCK_RETRY: Duration = Duration::from_secs(30);
/// How long the end of the program waits for a running backup to stop.
const STOP_WITHIN: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum RunnerState {
    /// Not started yet.
    Waiting,
    Running,
    /// Another SaveState makes the automatic backups of this configuration.
    OtherProgram,
    Failed {
        error: ErrorView,
    },
}

pub struct Background {
    /// A new one after each end: a stopped signal stays stopped.
    signal: Mutex<Signal>,
    thread: Mutex<Option<JoinHandle<()>>>,
    state: Mutex<RunnerState>,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            signal: Mutex::new(Signal::new()),
            thread: Mutex::new(None),
            state: Mutex::new(RunnerState::Waiting),
        }
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Background {
    fn signal(&self) -> Signal {
        locked(&self.signal).clone()
    }

    fn is_stopped(&self) -> bool {
        locked(&self.signal).is_stopped()
    }

    /// Starts the scheduler, once (again after [`Background::stop_scheduler`]).
    pub fn start(&self, app: &AppHandle, service: &Arc<AppService>) {
        let mut thread = locked(&self.thread);
        if thread.is_some() || self.is_stopped() {
            return;
        }
        let (app, service, signal) = (app.clone(), Arc::clone(service), self.signal());
        *thread = std::thread::Builder::new()
            .name("auto-backup".into())
            .spawn(move || run(&app, &service, &signal))
            .map_err(|error| tracing::error!("Automatic backup could not start: {error}"))
            .ok();
    }

    /// The user saved profiles or settings: use them now.
    pub fn reload(&self) {
        self.signal().reload();
    }

    pub fn state(&self) -> RunnerState {
        locked(&self.state).clone()
    }

    /// Ends the scheduler, which releases `auto_backup.lock`; it can start
    /// again. The caller holds the jobs, so none is interrupted.
    pub fn stop_scheduler(&self) {
        self.signal().stop();
        let thread = locked(&self.thread).take();
        if let Some(thread) = thread {
            let since = Instant::now();
            while !thread.is_finished() && since.elapsed() < STOP_WITHIN {
                std::thread::sleep(Duration::from_millis(20));
            }
            if !thread.is_finished() {
                tracing::warn!("Automatic backup is slow to stop");
            }
        }
        *locked(&self.signal) = Signal::new();
        *locked(&self.state) = RunnerState::Waiting;
    }

    /// Ends the scheduler and any running job, waiting a few seconds for
    /// it to leave its files in order. Not from the main thread.
    pub fn stop(&self, service: Option<&AppService>) {
        self.signal().stop();
        let since = Instant::now();
        while since.elapsed() < STOP_WITHIN {
            let busy = service.is_some_and(AppService::is_busy);
            if busy && let Some(service) = service {
                // Every time: a job that was just starting resets it.
                service.cancel();
            }
            let running = locked(&self.thread)
                .as_ref()
                .is_some_and(|thread| !thread.is_finished());
            if !busy && !running {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn set_state(app: &AppHandle, state: RunnerState) {
    let app_state = app.state::<AppState>();
    {
        let mut current = locked(&app_state.background.state);
        if *current == state {
            return;
        }
        current.clone_from(&state);
    }
    let _ = app.emit("auto-backup-state", state);
}

fn run(app: &AppHandle, service: &AppService, signal: &Signal) {
    let sink = Reporter {
        app: app.clone(),
        told: Mutex::new(HashMap::new()),
    };
    loop {
        match service.run_auto_backup(signal, &sink, &sink) {
            Ok(()) => return,
            Err(ServiceError::AutoBackupRunning(_)) => set_state(app, RunnerState::OtherProgram),
            Err(error) => {
                let error = error.view();
                set_state(app, RunnerState::Failed { error });
            }
        }
        if !signal.wait(LOCK_RETRY) {
            return;
        }
    }
}

/// Turns what the scheduler does into notifications and page events.
struct Reporter {
    app: AppHandle,
    /// The last problem told for each profile (`true`: with its upload).
    /// The scheduler tries again by itself: the same problem is told once,
    /// not every few minutes.
    told: Mutex<HashMap<(String, bool), &'static str>>,
}

impl Reporter {
    fn backup_done(&self, profile: &str) {
        let state = self.app.state::<AppState>();
        let found = state
            .service
            .as_ref()
            .ok()
            .and_then(|service| service.notice_profile(profile));
        locked(&self.told).remove(&(profile.to_owned(), false));
        toast::show(
            &self.app,
            Notice::AutoBackup {
                profile: profile.to_owned(),
                error: None,
                kept: found.as_ref().and_then(|found| found.kept),
                max_backups: found.as_ref().map(|found| found.max_backups),
            },
            found.as_ref().and_then(Game::of),
            toast::AUTO_BACKUP_DURATION_MS,
            found.and_then(|found| found.folder),
        );
    }

    fn problem(&self, profile: &str, code: &'static str, message: &str, upload: bool) {
        let state = self.app.state::<AppState>();
        // Stopped by the end of the program: nothing went wrong.
        if state.background.is_stopped() {
            return;
        }
        if locked(&self.told).insert((profile.to_owned(), upload), code) == Some(code) {
            return;
        }
        let error = Problem {
            code: code.to_owned(),
            message: message.to_owned(),
        };
        let profile = profile.to_owned();
        let game = state
            .service
            .as_ref()
            .ok()
            .and_then(|service| Game::of(&service.notice_profile(&profile)?));
        let notice = if upload {
            let provider = toast::provider(&self.app);
            Notice::UploadFailed {
                profile,
                provider,
                error,
            }
        } else {
            Notice::AutoBackup {
                profile,
                error: Some(error),
                kept: None,
                max_backups: None,
            }
        };
        toast::show(
            &self.app,
            notice,
            game,
            toast::AUTO_BACKUP_DURATION_MS,
            None,
        );
    }

    /// Save folders that disappeared: one notification for all of them.
    /// The scheduler sends each once.
    fn saves_missing(&self, kind: MissingKind, found: &[MissingSaves]) {
        let state = self.app.state::<AppState>();
        {
            // A backup that finds the same out does not tell it again.
            let mut told = locked(&self.told);
            for missing in found {
                told.insert((missing.profile.clone(), false), "pathsMissing");
            }
        }
        let game = match found {
            [one] => state
                .service
                .as_ref()
                .ok()
                .and_then(|service| Game::of(&service.notice_profile(&one.profile)?)),
            _ => None,
        };
        let notice = Notice::SavesMissing {
            drive_away: kind == MissingKind::DriveAway,
            profiles: found
                .iter()
                .map(|missing| MissingProfile {
                    name: missing.profile.clone(),
                    partly: missing.partly,
                })
                .collect(),
        };
        toast::show(
            &self.app,
            notice,
            game,
            toast::SAVES_MISSING_DURATION_MS,
            None,
        );
    }

    /// The result of a startup or periodic sync, when the user wants it. A
    /// sync that found nothing new says nothing (3.x told it every time).
    fn synced(&self, uploaded: usize, error: Option<(&'static str, &str)>) {
        let state = self.app.state::<AppState>();
        if state.background.is_stopped() {
            return;
        }
        // One name for every profile: the sync is not about one of them.
        let key = (String::new(), true);
        let error = if let Some((code, message)) = error {
            // Tried again by itself: the same problem is told once.
            if locked(&self.told).insert(key, code) == Some(code) {
                return;
            }
            Some(Problem {
                code: code.to_owned(),
                message: message.to_owned(),
            })
        } else {
            locked(&self.told).remove(&key);
            if uploaded == 0 {
                return;
            }
            None
        };
        let wanted = state
            .service
            .as_ref()
            .is_ok_and(|service| service.cloud_notifications());
        if !wanted {
            return;
        }
        let notice = Notice::Sync {
            provider: toast::provider(&self.app),
            uploaded,
            error,
        };
        toast::show(&self.app, notice, None, toast::DURATION_MS, None);
    }

    /// The name of the profile whose backups are in `folder`.
    fn profile_of(&self, folder: &str) -> Option<String> {
        let state = self.app.state::<AppState>();
        let service = state.service.as_ref().ok()?;
        service.read_config(|store| {
            store
                .profiles()
                .profiles
                .iter()
                .find(|profile| {
                    profile
                        .as_saves()
                        .is_some_and(|saves| saves.backup_folder.as_str() == folder)
                })
                .map(|profile| profile.name.clone())
        })
    }
}

impl SchedulerSink for Reporter {
    fn emit(&self, event: SchedulerEvent) {
        match &event {
            // The first event after the lock was taken.
            SchedulerEvent::Watching { .. } => set_state(&self.app, RunnerState::Running),
            SchedulerEvent::BackupDone { profile, .. } => self.backup_done(profile),
            SchedulerEvent::BackupNotDone {
                profile,
                code,
                message,
                ..
            } => self.problem(profile, code, message, false),
            SchedulerEvent::SavesMissing { kind, profiles } => self.saves_missing(*kind, profiles),
            SchedulerEvent::UploadDone { folders, .. } => {
                toast::set_cloud(&self.app, folders, CloudState::Synced);
                for folder in folders {
                    if let Some(profile) = self.profile_of(folder) {
                        locked(&self.told).remove(&(profile, true));
                    }
                }
            }
            SchedulerEvent::UploadNotDone {
                folders,
                code,
                message,
                retry_in_seconds,
            } => {
                toast::set_cloud(&self.app, folders, CloudState::Failed);
                // Without a retry only the user can solve it.
                if retry_in_seconds.is_none() {
                    for folder in folders {
                        let profile = self.profile_of(folder).unwrap_or_else(|| folder.clone());
                        self.problem(&profile, code, message, true);
                    }
                }
            }
            SchedulerEvent::SyncDone { uploaded, .. } => self.synced(*uploaded, None),
            SchedulerEvent::SyncNotDone { code, message, .. } => {
                self.synced(0, Some((code, message)));
            }
            _ => {}
        }
        let _ = self.app.emit("auto-backup", event);
    }
}

/// The jobs the scheduler runs. The page does not get their progress: its
/// progress bar belongs to the jobs of the user.
impl EventSink for Reporter {
    fn emit(&self, event: ServiceEvent) {
        if let ServiceEvent::JobStarted {
            kind: JobKind::Cloud,
            profiles,
            ..
        } = event
        {
            toast::set_cloud(&self.app, &profiles, CloudState::Uploading);
        }
    }
}
