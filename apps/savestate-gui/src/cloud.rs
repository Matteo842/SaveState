//! The commands of the Cloud panel. All of them talk to a server or to the
//! keychain, so they run on a background thread: the window stays alive
//! when a server is slow or absent.
//!
//! A password goes one way: typed in the page, through here, into the
//! system keychain. No command gives one back.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ss_service::{
    AppService, CloudAutoLinkView, CloudDeleteView, CloudDirection, CloudFolderRow, CloudLinkInfo,
    CloudLinkTarget, CloudLocalView, CloudSetupView, CloudStorageView, CloudSyncSettings,
    CloudSyncView, LoginPages, PasteHandle, ProviderKind, ProviderSetup, RommGameRow,
    RommGamesView, RommNewGameView, RommPlatformRow, ServiceError,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::commands::{Answer, PageEvents, blocking, failure, service};

/// 3.x gave the browser three minutes; two-step sign-in can take longer.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// The sign-in that waits for the browser, for a pasted address.
#[derive(Default)]
pub struct GoogleSignIn(Mutex<Option<PasteHandle>>);

impl GoogleSignIn {
    fn set(&self, handle: Option<PasteHandle>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = handle;
    }

    fn get(&self) -> Option<PasteHandle> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Runs `work` with the service on a background thread.
async fn with_service<T: Send + 'static>(
    state: &AppState,
    work: impl FnOnce(&AppService) -> Result<T, ServiceError> + Send + 'static,
) -> Answer<T> {
    let service = service(state)?;
    blocking(move || work(&service).map_err(|error| error.view())).await
}

/// The forms and settings of the panel (no network).
#[tauri::command]
pub async fn cloud_setup(state: State<'_, AppState>) -> Answer<CloudSetupView> {
    with_service(&state, AppService::cloud_setup).await
}

/// The provider chosen in the list, saved at once as in 3.x.
#[tauri::command]
pub async fn cloud_set_provider(provider: String, state: State<'_, AppState>) -> Answer<()> {
    let kind = ProviderKind::parse(&provider)
        .ok_or_else(|| failure("invalidValue", &format!("no provider {provider:?}")))?;
    let answer = with_service(&state, move |service| service.cloud_set_provider(kind)).await;
    state.background.reload();
    answer
}

/// "Test Connection" of a provider dialog: nothing is saved.
#[tauri::command]
pub async fn cloud_test(setup: ProviderSetup, state: State<'_, AppState>) -> Answer<()> {
    with_service(&state, move |service| service.cloud_test(&setup)).await
}

/// "Save" of a provider dialog.
#[tauri::command]
pub async fn cloud_save_setup(setup: ProviderSetup, state: State<'_, AppState>) -> Answer<()> {
    let answer = with_service(&state, move |service| service.cloud_save_setup(&setup)).await;
    state.background.reload();
    answer
}

/// "Save" of the cloud settings: the scheduler uses them at once.
#[tauri::command]
pub async fn cloud_save_sync(
    settings: CloudSyncSettings,
    state: State<'_, AppState>,
) -> Answer<()> {
    let answer = with_service(&state, move |service| service.cloud_save_sync(&settings)).await;
    state.background.reload();
    answer
}

/// The side of the table that is on this computer.
#[tauri::command]
pub async fn cloud_local(state: State<'_, AppState>) -> Answer<CloudLocalView> {
    with_service(&state, |service| Ok(service.cloud_local())).await
}

/// Connects and lists the folders in the cloud.
#[tauri::command]
pub async fn cloud_folders(state: State<'_, AppState>) -> Answer<Vec<CloudFolderRow>> {
    with_service(&state, AppService::cloud_folders).await
}

#[tauri::command]
pub async fn cloud_storage(state: State<'_, AppState>) -> Answer<CloudStorageView> {
    with_service(&state, AppService::cloud_storage).await
}

/// Upload or download of these backup folders. Progress comes as
/// `service-event`, `cancel_job` stops it.
#[tauri::command]
pub async fn cloud_sync(
    direction: CloudDirection,
    folders: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<CloudSyncView> {
    with_service(&state, move |service| {
        service.cloud_sync(direction, Some(&folders), &PageEvents(app))
    })
    .await
}

#[tauri::command]
pub async fn cloud_delete(
    folders: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<CloudDeleteView> {
    with_service(&state, move |service| {
        service.cloud_delete_folders(&folders, &PageEvents(app))
    })
    .await
}

/// Gives downloaded folders their profile when there is one right answer.
#[tauri::command]
pub async fn cloud_auto_link(
    folders: Vec<String>,
    state: State<'_, AppState>,
) -> Answer<CloudAutoLinkView> {
    let answer = with_service(&state, move |service| Ok(service.cloud_auto_link(&folders))).await;
    state.background.reload();
    answer
}

#[tauri::command]
pub async fn cloud_link_info(folder: String, state: State<'_, AppState>) -> Answer<CloudLinkInfo> {
    with_service(&state, move |service| service.cloud_link_info(&folder)).await
}

/// "Set Up Downloaded Backup": exactly one of `profile` (an id) and
/// `new_name`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkArgs {
    folder: String,
    profile: Option<String>,
    new_name: String,
    /// `None`: the profile keeps its own.
    save_paths: Option<Vec<PathBuf>>,
}

#[tauri::command]
pub async fn cloud_link(link: LinkArgs, state: State<'_, AppState>) -> Answer<()> {
    let answer = with_service(&state, move |service| {
        let target = link
            .profile
            .map_or(CloudLinkTarget::New(link.new_name), |id| {
                CloudLinkTarget::Existing(id)
            });
        service
            .cloud_link(&link.folder, &target, link.save_paths)
            .map(drop)
    })
    .await;
    state.background.reload();
    answer
}

/// The games of `RomM` that look like `text`.
#[tauri::command]
pub async fn romm_games(text: String, state: State<'_, AppState>) -> Answer<RommGamesView> {
    with_service(&state, move |service| service.romm_games(&text)).await
}

#[tauri::command]
pub async fn romm_linked_game(
    folder: String,
    state: State<'_, AppState>,
) -> Answer<Option<RommGameRow>> {
    with_service(&state, move |service| service.romm_linked_game(&folder)).await
}

/// The consoles a new game of `RomM` can go to.
#[tauri::command]
pub async fn romm_platforms(state: State<'_, AppState>) -> Answer<Vec<RommPlatformRow>> {
    with_service(&state, AppService::romm_platforms).await
}

#[tauri::command]
pub async fn romm_create_game(
    name: String,
    platform: Option<u64>,
    state: State<'_, AppState>,
) -> Answer<RommNewGameView> {
    with_service(&state, move |service| {
        service.romm_create_game(&name, platform)
    })
    .await
}

/// The new game, once `RomM` has scanned its file.
#[tauri::command]
pub async fn romm_new_game(
    platform: u64,
    file: String,
    state: State<'_, AppState>,
) -> Answer<Option<RommGameRow>> {
    with_service(&state, move |service| {
        service.romm_new_game(platform, &file)
    })
    .await
}

/// "Link to `RomM`"; `game` `None` takes the link away.
#[tauri::command]
pub async fn romm_link(
    folder: String,
    game: Option<u64>,
    state: State<'_, AppState>,
) -> Answer<()> {
    let answer = with_service(&state, move |service| {
        service.romm_link(&folder, game).map(drop)
    })
    .await;
    state.background.reload();
    answer
}

/// The sign-in waits for the browser.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GoogleAddress {
    url: String,
    /// False: the user must copy the address into a browser.
    opened: bool,
}

/// Signs in to Google Drive: opens the browser, sends the address to the
/// page (`google-sign-in`) and waits. `cancel_job` stops it. `pages`: the
/// words the browser shows at the end.
#[tauri::command]
pub async fn cloud_google_login(
    pages: LoginPages,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<()> {
    let answer = with_service(&state, {
        let app = app.clone();
        move |service| {
            service
                .cloud_google_login_with(
                    pages,
                    &mut |url, paste| {
                        app.state::<AppState>().google_sign_in.set(Some(paste));
                        let address = GoogleAddress {
                            url: url.to_owned(),
                            opened: open::that_detached(url).is_ok(),
                        };
                        let _ = app.emit("google-sign-in", address);
                    },
                    LOGIN_TIMEOUT,
                )
                .map(drop)
        }
    })
    .await;
    state.google_sign_in.set(None);
    state.background.reload();
    answer
}

/// The address the browser ended on, when it could not reach this program.
#[tauri::command]
pub async fn cloud_google_paste(address: String, state: State<'_, AppState>) -> Answer<()> {
    let handle = state
        .google_sign_in
        .get()
        .ok_or_else(|| failure("pasteNotWaiting", &"no sign-in is waiting"))?;
    handle
        .submit(&address)
        .map_err(|error| failure(error.code(), &error))
}

/// Forgets the sign-in; false when there was none.
#[tauri::command]
pub async fn cloud_google_logout(state: State<'_, AppState>) -> Answer<bool> {
    let answer = with_service(&state, AppService::cloud_google_logout).await;
    state.background.reload();
    answer
}

/// A save file for "Set Up Downloaded Backup" (`pick_folder` for a folder).
#[tauri::command]
pub async fn pick_file(title: String, window: WebviewWindow) -> Answer<Option<String>> {
    let app = window.app_handle().clone();
    blocking(move || {
        Ok(app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .blocking_pick_file()
            .and_then(|path| path.into_path().ok())
            .map(|path| path.display().to_string()))
    })
    .await
}
