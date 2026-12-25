//! The questions before the first screen (`ss_service::startup`) and the
//! log panel: thin commands, as `commands.rs`.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use ss_service::ss_log::{self, Level, Line};
use ss_service::{FirstSetup, StartupView};
use tauri::{AppHandle, Manager, State};

use crate::commands::{Answer, blocking, service};
use crate::{AppState, controller, handover, updates};

/// What the user answered.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum StartupAnswer {
    /// Look again: the drive may be ready now.
    Retry,
    SetUpAgain,
    UsePortable,
    RefusePortable,
    /// The first launch window, saved or cancelled with "use the defaults".
    Save {
        setup: Box<FirstSetup>,
    },
    Defaults,
    /// The notice about SaveState 3 (its copy, and that it is open).
    From3xSeen,
    /// The broken files, from the copy in this backup folder (`None`: the
    /// one of the settings).
    Restore {
        folder: Option<PathBuf>,
    },
    BackupFolder {
        folder: PathBuf,
        create: bool,
    },
}

#[tauri::command]
pub async fn startup_state(problems_seen: bool, state: State<'_, AppState>) -> Answer<StartupView> {
    let service = service(&state)?;
    blocking(move || Ok(service.startup(problems_seen))).await
}

/// Does what the user answered; the page asks for the state again.
#[tauri::command]
pub async fn startup_answer(answer: StartupAnswer, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || {
        match answer {
            StartupAnswer::Retry => service.read_again(),
            StartupAnswer::SetUpAgain => service.set_up_again(),
            StartupAnswer::UsePortable => service.use_portable_found(),
            StartupAnswer::RefusePortable => service.refuse_portable_found(),
            StartupAnswer::Save { setup } => service.first_setup(&setup).map(drop),
            StartupAnswer::Defaults => service.use_defaults(),
            StartupAnswer::From3xSeen => {
                service.from_3x_seen();
                Ok(())
            }
            StartupAnswer::Restore { folder } => {
                service.restore_broken(folder.as_deref()).map(drop)
            }
            StartupAnswer::BackupFolder { folder, create } => {
                service.choose_backup_folder(&folder, create)
            }
        }
        .map_err(|error| error.view())
    })
    .await
}

/// The first launch window looks for a configuration in the typed folder.
#[tauri::command]
pub async fn has_configuration(folder: String, state: State<'_, AppState>) -> Answer<bool> {
    let service = service(&state)?;
    blocking(move || Ok(service.has_configuration(&folder))).await
}

/// Nothing is left to ask: automatic backup and the check for updates start.
#[tauri::command]
pub async fn startup_done(app: AppHandle, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    if !state.ready.swap(true, Ordering::SeqCst) {
        state.background.start(&app, &service);
        updates::at_startup(&app, &service);
        // The answers may have changed the configuration.
        controller::follow_settings(&app);
    }
    Ok(())
}

/// "Quit" and "Cancel" of the questions.
#[tauri::command]
pub async fn quit_app(app: AppHandle) -> Answer<()> {
    crate::quit(&app, "the user chose to quit at a question");
    Ok(())
}

/// The page has changes that are not saved: it wants to ask before the end
/// (`close-asked`).
#[tauri::command]
pub async fn set_unsaved(on: bool, state: State<'_, AppState>) -> Answer<()> {
    state.unsaved.store(on, Ordering::SeqCst);
    Ok(())
}

/// The configuration is in another folder now.
#[tauri::command]
pub async fn restart_app(app: AppHandle) -> Answer<()> {
    blocking(move || handover::restart(&app)).await
}

/// "Portable Mode" in the settings. SaveState has to start again after it.
#[tauri::command]
pub async fn switch_portable(on: bool, app: AppHandle) -> Answer<()> {
    blocking(move || {
        let service = app.state::<AppState>().service.clone()?;
        service
            .switch_portable(on)
            .map(drop)
            .map_err(|error| error.view())
    })
    .await
}

/// The Console Log panel.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogView {
    lines: Vec<Line>,
    /// Developer mode.
    detailed: bool,
}

/// The lines newer than `after` (0: all that are in memory).
#[tauri::command]
pub async fn log_lines(after: u64) -> Answer<LogView> {
    Ok(LogView {
        lines: ss_log::lines_after(after),
        detailed: ss_log::is_detailed(),
    })
}

/// A line of the page.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PageLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl From<PageLevel> for Level {
    fn from(level: PageLevel) -> Self {
        match level {
            PageLevel::Debug => Self::Debug,
            PageLevel::Info => Self::Info,
            PageLevel::Warning => Self::Warning,
            PageLevel::Error => Self::Error,
        }
    }
}

#[tauri::command]
pub async fn log_message(level: PageLevel, text: String) -> Answer<()> {
    match Level::from(level) {
        Level::Debug => tracing::debug!("{text}"),
        Level::Info => tracing::info!("{text}"),
        Level::Warning => tracing::warn!("{text}"),
        Level::Error => tracing::error!("{text}"),
    }
    Ok(())
}

/// The folder button of the Console Log panel.
#[tauri::command]
pub async fn open_log_folder(state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || service.open_log_folder().map_err(|error| error.view())).await
}

/// The long press on the log button (3.x "Developer Mode").
#[tauri::command]
pub async fn set_developer_mode(on: bool) -> Answer<()> {
    ss_log::set_detailed(on);
    tracing::info!("Developer Mode {}", if on { "ENABLED" } else { "DISABLED" });
    Ok(())
}
