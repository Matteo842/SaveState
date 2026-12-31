//! The commands that add games: "Find Games", the Minecraft worlds and
//! the "Manage Profiles" list. The results of the two long searches (the
//! Steam store and the saves of many games) come one by one through a
//! Tauri `Channel`, and each search has its own stop flag: neither is a
//! service job, so a backup can run in the meantime.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use ss_service::{
    AnalysisStep, BatchProfiles, BatchSaved, Detection, FoundGamesView, GameSource, GameToAnalyze,
    MinecraftSourceView, SaveListView, SteamAccountView, SteamCloudStep,
};
use tauri::State;
use tauri::ipc::Channel;

use crate::AppState;
use crate::commands::{Answer, blocking, service};

/// The stop flag of the search that runs now. A new search stops the one
/// before it.
#[derive(Default)]
pub struct Stoppable(Mutex<Arc<AtomicBool>>);

impl Stoppable {
    fn start(&self) -> Arc<AtomicBool> {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.store(true, Ordering::Relaxed);
        *now = Arc::default();
        now.clone()
    }

    pub fn stop(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store(true, Ordering::Relaxed);
    }
}

/// The searches of this file (`AppState::searches`).
#[derive(Default)]
pub struct Searches {
    steam_cloud: Stoppable,
    analysis: Stoppable,
}

/// "Find Games": the games of this computer.
#[tauri::command]
pub async fn find_games(state: State<'_, AppState>) -> Answer<FoundGamesView> {
    let service = service(&state)?;
    blocking(move || {
        let places = service.launcher_places();
        Ok(service.find_games(service.steam_path().as_deref(), &places))
    })
    .await
}

/// The kept list of save folders, when there is one.
#[tauri::command]
pub async fn save_list(state: State<'_, AppState>) -> Answer<Option<SaveListView>> {
    let service = service(&state)?;
    blocking(move || Ok(service.save_list())).await
}

/// Downloads the list of save folders: only when the user asks for it.
#[tauri::command]
pub async fn update_save_list(state: State<'_, AppState>) -> Answer<SaveListView> {
    let service = service(&state)?;
    blocking(move || {
        service
            .update_save_list(service.save_list_source().as_ref())
            .map_err(|error| error.view())
    })
    .await
}

/// The Steam Cloud status of the games: the store is asked for the unknown
/// ones, all of them with `refresh`. Returns when it is finished or
/// stopped.
#[tauri::command]
pub async fn steam_cloud(
    app_ids: Vec<String>,
    refresh: bool,
    on_step: Channel<SteamCloudStep>,
    state: State<'_, AppState>,
) -> Answer<()> {
    let service = service(&state)?;
    let cancel = state.searches.steam_cloud.start();
    blocking(move || {
        service
            .steam_cloud(
                &app_ids,
                service.steam_store().as_ref(),
                refresh,
                &cancel,
                &mut |step| {
                    let _ = on_step.send(step);
                },
            )
            .map(drop)
            .map_err(|error| error.view())
    })
    .await
}

/// The "Find Games" page was closed.
#[tauri::command]
pub async fn stop_steam_cloud(state: State<'_, AppState>) -> Answer<()> {
    state.searches.steam_cloud.stop();
    Ok(())
}

#[tauri::command]
pub async fn steam_accounts(state: State<'_, AppState>) -> Answer<Vec<SteamAccountView>> {
    let service = service(&state)?;
    blocking(move || Ok(service.steam_accounts(service.steam_path().as_deref()))).await
}

/// The save-folder search for one Steam game (`cancel_job`
/// stops it, as for a dropped game).
#[tauri::command]
pub async fn search_steam_game(
    app_id: String,
    account: Option<String>,
    state: State<'_, AppState>,
) -> Answer<Detection> {
    let service = service(&state)?;
    blocking(move || {
        service
            .search_steam_game(&app_id, account.as_deref(), service.steam_path().as_deref())
            .map_err(|error| error.view())
    })
    .await
}

/// "Select from Minecraft World...".
#[tauri::command]
pub async fn minecraft_worlds(state: State<'_, AppState>) -> Answer<Vec<MinecraftSourceView>> {
    let service = service(&state)?;
    blocking(move || Ok(service.minecraft_worlds())).await
}

/// "Start Analysis": the saves of each game. Returns false when stopped.
#[tauri::command]
pub async fn analyze_games(
    source: GameSource,
    games: Vec<GameToAnalyze>,
    on_step: Channel<AnalysisStep>,
    state: State<'_, AppState>,
) -> Answer<bool> {
    let service = service(&state)?;
    let cancel = state.searches.analysis.start();
    blocking(move || {
        service
            .analyze_games(
                &source,
                &games,
                service.steam_path().as_deref(),
                &cancel,
                &mut |step| {
                    let _ = on_step.send(step);
                },
            )
            .map_err(|error| error.view())
    })
    .await
}

#[tauri::command]
pub async fn stop_analysis(state: State<'_, AppState>) -> Answer<()> {
    state.searches.analysis.stop();
    Ok(())
}

/// "Add N profiles": all in one write.
#[tauri::command]
pub async fn create_profiles(
    batch: BatchProfiles,
    state: State<'_, AppState>,
) -> Answer<BatchSaved> {
    let service = service(&state)?;
    let answer = blocking(move || {
        service
            .create_profiles(&batch)
            .map_err(|error| error.view())
    })
    .await;
    state.background.reload();
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_search_stops_the_one_before() {
        let searches = Stoppable::default();
        let first = searches.start();
        assert!(!first.load(Ordering::Relaxed));
        let second = searches.start();
        assert!(first.load(Ordering::Relaxed));
        assert!(!second.load(Ordering::Relaxed));
        searches.stop();
        assert!(second.load(Ordering::Relaxed));
    }
}
