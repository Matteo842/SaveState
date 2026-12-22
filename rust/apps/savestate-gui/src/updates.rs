//! Updates in the window (3.x `UpdateManager`): one state for the title bar
//! and the "SaveState Update" dialog, sent to the page as `update-state`.
//!
//! - The automatic check runs once, 1.5 s after the window is usable (3.x),
//!   when the setting is on. It is silent: no network, no release and a
//!   skipped release change nothing but a line in the log.
//! - "Download update" and "Install and restart" are two steps. Between
//!   them the checked program waits next to this one; the installation
//!   checks it again.
//! - The installation never runs together with a backup, a restore or a
//!   cloud transfer: it is refused with `busy` and the download stays.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use ss_service::{
    AppService, CancelToken, DownloadedUpdate, ErrorView, Restart, ServiceError, UpdateView,
};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::{Answer, blocking, failure, service};
use crate::{AppState, handover};

const EVENT: &str = "update-state";
/// 3.x `QTimer.singleShot(1500, ...)`.
const CHECK_AFTER: Duration = Duration::from_millis(1500);
/// The page redraws its progress at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
/// How long the new program may take until its window is painted. The first
/// start of a new file is slow (antivirus, a cold disk), and giving up too
/// early would undo a good update.
const START_WITHIN: Duration = Duration::from_secs(90);
/// How long the old program may take to end.
const CLEAN_WITHIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Phase {
    /// Never checked, or nothing to say about an automatic check.
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading {
        done: u64,
        total: u64,
    },
    /// Checked and waiting for "Install and restart".
    Downloaded,
    Installing,
    Failed {
        error: ErrorView,
    },
}

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    #[serde(flatten)]
    phase: Phase,
    /// The release of the last check.
    release: Option<UpdateView>,
}

#[derive(Default)]
struct Inner {
    state: UpdateState,
    downloaded: Option<DownloadedUpdate>,
    cancel: Option<CancelToken>,
}

#[derive(Default)]
pub struct Updates {
    inner: Mutex<Inner>,
}

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_installing(&self) -> bool {
        self.lock().state.phase == Phase::Installing
    }

    /// Stops a download and removes what waits next to the program (this
    /// program ends).
    pub fn forget_download(&self) {
        let mut inner = self.lock();
        if let Some(cancel) = &inner.cancel {
            cancel.cancel();
        }
        inner.downloaded = None;
    }

    /// Goes to `next` when the current phase allows it: two clicks, or a
    /// click during the automatic check, never start the same work twice.
    fn begin(&self, app: &AppHandle, next: Phase, from: impl Fn(&Phase) -> bool) -> bool {
        let mut inner = self.lock();
        if !from(&inner.state.phase) {
            return false;
        }
        inner.state.phase = next;
        let state = inner.state.clone();
        drop(inner);
        let _ = app.emit(EVENT, state);
        true
    }
}

fn set(app: &AppHandle, change: impl FnOnce(&mut Inner)) {
    let app_state = app.state::<AppState>();
    let mut inner = app_state.updates.lock();
    change(&mut inner);
    let state = inner.state.clone();
    drop(inner);
    let _ = app.emit(EVENT, state);
}

fn failed(app: &AppHandle, error: &ServiceError) {
    let error = error.view();
    set(app, |inner| inner.state.phase = Phase::Failed { error });
}

/// Nothing is being done that a new check would disturb.
fn may_check(phase: &Phase) -> bool {
    matches!(
        phase,
        Phase::Idle | Phase::UpToDate | Phase::Available | Phase::Failed { .. }
    )
}

/// After the window is usable: removes what the last update left, then the
/// automatic check.
pub fn at_startup(app: &AppHandle, service: &Arc<AppService>) {
    let (app, service) = (app.clone(), Arc::clone(service));
    let _ = std::thread::Builder::new()
        .name("updates".into())
        .spawn(move || {
            std::thread::sleep(CHECK_AFTER);
            if service.update_check_on_startup() {
                check_quietly(&app, &service);
            }
            service.finish_update(CLEAN_WITHIN);
        });
}

fn log_release(view: &UpdateView) {
    tracing::info!(
        "Newest release: {} (newer: {}, skipped: {})",
        view.latest,
        view.newer,
        view.skipped
    );
}

fn check_quietly(app: &AppHandle, service: &AppService) {
    let Ok(updater) = service.updater() else {
        tracing::debug!("No check for updates in a sandbox without a test server");
        return;
    };
    // The page sees nothing until there is something to see.
    let checked = service.check_for_update(&updater, None);
    let view = match checked {
        Ok(view) => view,
        Err(error) => {
            tracing::info!("The check for updates did not work: {error}");
            return;
        }
    };
    log_release(&view);
    if !view.newer || view.skipped {
        return;
    }
    set(app, |inner| {
        // The user may have opened the dialog and checked meanwhile.
        if inner.state.phase == Phase::Idle {
            inner.state.phase = Phase::Available;
            inner.state.release = Some(view);
        }
    });
}

#[tauri::command]
pub async fn update_state(state: State<'_, AppState>) -> Answer<UpdateState> {
    Ok(state.updates.lock().state.clone())
}

/// "Check for updates", "Check again", "Retry".
#[tauri::command]
pub async fn update_check(app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    if !state.updates.begin(&app, Phase::Checking, may_check) {
        return Ok(());
    }
    blocking(move || {
        let checked = service
            .updater()
            .and_then(|updater| service.check_for_update(&updater, None));
        match checked {
            Ok(view) => {
                log_release(&view);
                set(&app, |inner| {
                    inner.state.phase = if view.newer {
                        Phase::Available
                    } else {
                        Phase::UpToDate
                    };
                    inner.state.release = Some(view);
                });
            }
            Err(error) => failed(&app, &error),
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn update_download(app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    let first = Phase::Downloading { done: 0, total: 0 };
    if !state
        .updates
        .begin(&app, first, |phase| *phase == Phase::Available)
    {
        return Ok(());
    }
    let cancel = CancelToken::new();
    state.updates.lock().cancel = Some(cancel.clone());
    blocking(move || {
        let mut told = Instant::now();
        let mut progress = |p: ss_service::Progress| {
            if told.elapsed() >= PROGRESS_EVERY || p.done == p.total {
                told = Instant::now();
                set(&app, |inner| {
                    inner.state.phase = Phase::Downloading {
                        done: p.done,
                        total: p.total,
                    };
                });
            }
        };
        let result = service
            .updater()
            .and_then(|updater| service.download_update(&updater, None, &mut progress, &cancel));
        match result {
            Ok(Some(update)) => set(&app, |inner| {
                // A newer one may have come out since the check.
                if let Some(release) = &mut inner.state.release {
                    update.tag().clone_into(&mut release.latest);
                }
                inner.downloaded = Some(update);
                inner.state.phase = Phase::Downloaded;
            }),
            Ok(None) => set(&app, |inner| inner.state.phase = Phase::UpToDate),
            Err(error) if error.code() == "updateCancelled" => {
                tracing::info!("The download of the update was cancelled");
                set(&app, |inner| inner.state.phase = Phase::Available);
            }
            Err(error) => failed(&app, &error),
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn update_cancel(state: State<'_, AppState>) -> Answer<()> {
    if let Some(cancel) = &state.updates.lock().cancel {
        cancel.cancel();
    }
    Ok(())
}

/// "Install and restart". `busy`: a backup, restore or transfer runs; the
/// download stays and the user tries again.
#[tauri::command]
pub async fn update_install(app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || {
        let state = app.state::<AppState>();
        let jobs = service.hold_jobs().map_err(|error| error.view())?;
        if !state
            .updates
            .begin(&app, Phase::Installing, |phase| *phase == Phase::Downloaded)
        {
            return Ok(());
        }
        let Some(update) = state.updates.lock().downloaded.take() else {
            set(&app, |inner| inner.state.phase = Phase::Available);
            return Ok(());
        };
        handover::give_up(&app);
        let restart = Restart::AndConfirm {
            args: crate::args::for_restart(std::env::args_os().skip(1)),
            timeout: START_WITHIN,
        };
        let installed = service
            .updater()
            .and_then(|updater| service.install_downloaded(&updater, update, &restart));
        drop(jobs);
        match installed {
            Ok(_) => {
                // The new window is on screen: this one goes.
                set(&app, |inner| inner.state.phase = Phase::Idle);
                crate::quit(&app, "the new version is open");
            }
            Err(error) => {
                handover::take_back(&app);
                failed(&app, &error);
            }
        }
        Ok(())
    })
    .await
}

/// Whether a backup, a restore or a transfer runs now: the dialog takes its
/// "wait until it ends" away by itself.
#[tauri::command]
pub async fn is_busy(state: State<'_, AppState>) -> Answer<bool> {
    Ok(service(&state)?.is_busy())
}

/// "Skip this version" (`skip`), or no longer.
#[tauri::command]
pub async fn update_skip(skip: bool, app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    let Some(tag) = state
        .updates
        .lock()
        .state
        .release
        .as_ref()
        .map(|release| release.latest.clone())
    else {
        return Ok(());
    };
    blocking(move || {
        service
            .skip_update(skip.then_some(tag.as_str()))
            .map_err(|error| error.view())?;
        set(&app, |inner| {
            if let Some(release) = &mut inner.state.release {
                release.skipped = skip;
            }
        });
        Ok(())
    })
    .await
}

/// Opens a page in the browser: the release, or a link in its notes. The
/// text comes from outside, so only a plain `https` address is opened.
#[tauri::command]
pub async fn open_web_page(url: String) -> Answer<()> {
    if !is_web_page(&url) {
        return Err(failure("badAddress", &"only https pages are opened"));
    }
    blocking(move || open::that_detached(&url).map_err(|error| failure("openPage", &error))).await
}

fn is_web_page(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))
        && !url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "\"'`<>\\^{}|".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_pages_are_opened() {
        for good in [
            "https://github.com/Matteo842/SaveState/releases/tag/v4.1",
            "https://example.org?a=1&b=2#c",
        ] {
            assert!(is_web_page(good), "{good}");
        }
        for bad in [
            "http://github.com",
            "HTTPS:/github.com",
            "https://",
            "https:///etc/passwd",
            "https://user:password@github.com/",
            "https://github.com/\" & calc.exe",
            "https://github.com/a b",
            "https://github.com/\n",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "C:\\Windows\\System32\\calc.exe",
            "",
        ] {
            assert!(!is_web_page(bad), "{bad}");
        }
    }

    #[test]
    fn the_page_gets_one_flat_state() {
        let state = UpdateState {
            phase: Phase::Downloading { done: 1, total: 2 },
            release: None,
        };
        let json = serde_json::to_value(state).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"state": "downloading", "done": 1, "total": 2, "release": null})
        );
        assert!(!may_check(&Phase::Downloaded));
        assert!(!may_check(&Phase::Installing));
    }
}
