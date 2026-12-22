//! Giving the configuration over to another SaveState program: the one just
//! installed by an update, or this same program started again (portable
//! mode, a first launch that chose another folder).
//!
//! The next program must find three things free: the instance channel (else
//! it would only bring this window to the front and end), `auto_backup.lock`
//! and the jobs. So this program gives them up first, and takes them back
//! when the next one does not start.

use std::sync::PoisonError;

use ss_service::{ErrorView, InstanceListener, InstanceStart, ServiceError};
use tauri::{AppHandle, Manager};

use crate::commands::failure;
use crate::{AppState, on_instance_message};

/// Receives the messages of other starts from now on.
pub fn serve(app: &AppHandle, listener: InstanceListener) {
    let handle = app.clone();
    let server = listener.serve(move |line| on_instance_message(&handle, &line));
    let state = app.state::<AppState>();
    *state
        .instance
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(server);
}

/// Stops automatic backup (releasing its lock) and closes the instance
/// channel. The caller holds the jobs. Not from the main thread.
pub fn give_up(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.background.stop_scheduler();
    let server = state
        .instance
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(server) = server {
        server.release();
    }
}

/// The next program did not start: this one goes on as before.
pub fn take_back(app: &AppHandle) {
    let state = app.state::<AppState>();
    match ss_service::start_instance(&state.env, &[]) {
        InstanceStart::First(listener) => serve(app, listener),
        InstanceStart::Forwarded => {
            tracing::warn!("Another SaveState took the instance channel meanwhile");
        }
        InstanceStart::Failed(error) => {
            tracing::warn!("The instance channel is not available again: {error}");
        }
    }
    if let Ok(service) = &state.service {
        state.background.start(app, service);
    }
}

/// Starts this program again and ends this process.
///
/// # Errors
/// A job runs, or the program cannot be started: nothing changes then.
pub fn restart(app: &AppHandle) -> Result<(), ErrorView> {
    let state = app.state::<AppState>();
    let service = state.service.clone()?;
    let jobs = service.hold_jobs().map_err(|error| error.view())?;
    state.updates.forget_download();
    if tauri::is_dev() {
        // The page comes from the server of `tauri dev`, which ends with
        // this process: a new window would stay empty.
        tracing::info!("Development build: start SaveState again by hand");
        drop(jobs);
        crate::quit(app, "it starts again");
        return Ok(());
    }
    give_up(app);
    let started = ss_service::program_to_start().and_then(|program| {
        tracing::info!("Starting again: {}", program.display());
        std::process::Command::new(&program)
            .args(crate::args::for_restart(std::env::args_os().skip(1)))
            // This program may have been started by an update itself.
            .env_remove(ss_service::UPDATE_CONFIRM_ENV)
            .stdin(std::process::Stdio::null())
            .spawn()
            .map_err(|source| ServiceError::Io {
                path: program,
                source,
            })
    });
    match started {
        Ok(_) => {
            drop(jobs);
            crate::quit(app, "it starts again");
            Ok(())
        }
        Err(error) => {
            drop(jobs);
            take_back(app);
            Err(failure("restart", &error))
        }
    }
}
