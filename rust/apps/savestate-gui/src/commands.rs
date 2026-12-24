//! The commands the page calls (`invoke("name", {...})` in
//! `ui/src/api/service.ts`). Each one is thin: it calls `ss-service` and
//! returns its answer as JSON. Long work (backup, restore, file picker)
//! runs on a background thread so the window never freezes, and every
//! command is `async`: on Windows a command that creates a window must not
//! be synchronous (it blocks every later command, found in phase 0).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ss_service::{
    AppInfo, AppService, AutostartView, BackupChoices, BackupRow, DeleteReport, Detection,
    DropView, EmulatorProfiles, EmulatorProfilesAdded, ErrorView, EventSink, ForgetRomFolder,
    GameRequest, GroupEdit, GroupEditView, JobReport, NewGroup, NewProfile, OnlineSyncView,
    ProfileDeleted, ProfileEdit, ProfileEditView, ProfileRow, RestoreDiskView, RestorePreview,
    RestoreRequest, RomFolderRequest, ServiceError, ServiceEvent, SettingsEdit, SettingsView,
    ShortcutRequest, SystemProcesses,
};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::background::RunnerState;
use crate::drop_payload::{self, DropArgs};
use crate::theme;
use crate::toast::{self, Game, Notice, ToastContent};

pub type Answer<T> = Result<T, ErrorView>;

pub fn service(state: &AppState) -> Answer<Arc<AppService>> {
    state.service.clone()
}

/// An error of the window itself. The page shows only the words of `code`,
/// so the message goes to the log here.
pub fn failure(code: &'static str, message: &impl ToString) -> ErrorView {
    let message = message.to_string();
    tracing::error!("[{code}] {message}");
    ErrorView::new(code, message)
}

/// Runs blocking work on a background thread.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| failure("internal", &error))?
}

/// Forwards job events to the page as `service-event`.
pub struct PageEvents(pub AppHandle);

impl EventSink for PageEvents {
    fn emit(&self, event: ServiceEvent) {
        let _ = self.0.emit("service-event", event);
    }
}

/// The page is drawn, with its list and its pictures: show the window (with
/// `--minimized` it stays in the tray, or minimized when the desktop has no
/// tray). A question of the start (`asks`) always shows it: an invisible
/// program that waits for an answer would look dead.
///
/// Here an update is confirmed (`confirm_started`): the program runs, read
/// the configuration, and its page works. A new version that cannot get
/// this far is replaced with the old one. Returns the milliseconds since
/// the program started.
#[tauri::command]
pub async fn window_ready(
    asks: bool,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<u64> {
    let asks = match &state.service {
        Ok(_) => asks,
        Err(_) if ss_service::started_by_update() => {
            // The old version could read this configuration: it comes back.
            tracing::error!("This new version cannot open the configuration: it ends");
            ss_service::ss_log::flush(Duration::from_secs(2));
            window.app_handle().exit(1);
            return Err(failure("internal", &"the update is taken back"));
        }
        Err(_) => true,
    };
    if !state.start_minimized.swap(false, Ordering::SeqCst) || asks {
        window.show().map_err(|error| failure("internal", &error))?;
        let _ = window.set_focus();
    } else if !state.tray.is_usable() {
        let _ = window.minimize();
        window.show().map_err(|error| failure("internal", &error))?;
    }
    // The questions of the start can be answered with it too.
    crate::controller::follow_settings(window.app_handle());
    if ss_service::confirm_started() {
        tracing::info!("Updated: this is the new version");
    }
    let millis = u64::try_from(state.started.elapsed().as_millis()).unwrap_or(u64::MAX);
    crate::milestones::phase("window ready and on screen");
    if state.exit_when_ready {
        let app = window.app_handle().clone();
        std::thread::spawn(move || {
            // Left on screen briefly so an outside tool can see it.
            std::thread::sleep(Duration::from_millis(1500));
            crate::quit(&app, "started only to measure (--exit-when-ready)");
        });
    }
    Ok(millis)
}

#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> Answer<AppInfo> {
    Ok(service(&state)?.info())
}

#[tauri::command]
pub async fn list_profiles(
    without_backups: bool,
    state: State<'_, AppState>,
) -> Answer<Vec<ProfileRow>> {
    let service = service(&state)?;
    blocking(move || {
        Ok(if without_backups {
            service.profiles_without_backups()
        } else {
            service.profiles()
        })
    })
    .await
}

#[tauri::command]
pub async fn list_backups(profile: String, state: State<'_, AppState>) -> Answer<Vec<BackupRow>> {
    let service = service(&state)?;
    blocking(move || service.backups(&profile).map_err(|error| error.view())).await
}

#[tauri::command]
pub async fn set_favorite(
    profile: String,
    favorite: bool,
    state: State<'_, AppState>,
) -> Answer<()> {
    service(&state)?
        .set_favorite(&profile, favorite)
        .map_err(|error| error.view())
}

#[tauri::command]
pub async fn set_lock(
    profile: String,
    archive: Option<String>,
    state: State<'_, AppState>,
) -> Answer<()> {
    service(&state)?
        .set_lock(&profile, archive.map(PathBuf::from).as_deref())
        .map_err(|error| error.view())
}

#[tauri::command]
pub async fn delete_backups(
    profile: String,
    archives: Vec<String>,
    state: State<'_, AppState>,
) -> Answer<DeleteReport> {
    let service = service(&state)?;
    let archives: Vec<PathBuf> = archives.into_iter().map(PathBuf::from).collect();
    blocking(move || {
        service
            .delete_backups(&profile, &archives)
            .map_err(|error| error.view())
    })
    .await
}

/// The side in use (`dark` or `light`), and with `id` also its theme.
#[tauri::command]
pub async fn set_theme(
    theme: String,
    id: Option<String>,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<()> {
    let service = service(&state)?;
    service
        .set_theme(&theme, id.as_deref())
        .map_err(|error| error.view())?;
    // What is seen around the page while the window is resized.
    let _ = window.set_background_color(Some(theme::window_color(&service.info())));
    Ok(())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupArgs {
    profiles: Vec<String>,
    all: bool,
    #[serde(default)]
    skip_missing: bool,
    #[serde(default)]
    skip_unreadable: bool,
}

#[tauri::command]
pub async fn run_backup(
    request: BackupArgs,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<JobReport> {
    let service = service(&state)?;
    blocking(move || {
        let choices = BackupChoices {
            skip_missing: request.skip_missing,
            skip_unreadable: request.skip_unreadable,
        };
        service
            .backup(&request.profiles, request.all, choices, &PageEvents(app))
            .map_err(|error| error.view())
    })
    .await
}

/// `{ kind: "archive", profile, archive }`, `{ kind: "latest", profiles }` or
/// `{ kind: "loose", archive }`.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RestoreArgs {
    Archive { profile: String, archive: String },
    Latest { profiles: Vec<String> },
    Loose { archive: String },
}

impl From<RestoreArgs> for RestoreRequest {
    fn from(args: RestoreArgs) -> Self {
        match args {
            RestoreArgs::Archive { profile, archive } => Self::Archive {
                profile,
                archive: PathBuf::from(archive),
            },
            RestoreArgs::Latest { profiles } => Self::Latest { profiles },
            RestoreArgs::Loose { archive } => Self::Loose {
                archive: PathBuf::from(archive),
            },
        }
    }
}

#[tauri::command]
pub async fn preview_restore(
    request: RestoreArgs,
    state: State<'_, AppState>,
) -> Answer<RestorePreview> {
    let service = service(&state)?;
    let request = RestoreRequest::from(request);
    blocking(move || {
        service
            .preview_restore(&request)
            .map_err(|error| error.view())
    })
    .await
}

/// The disk of an xemu profile and whether it can be used now; nothing for
/// the other profiles.
#[tauri::command]
pub async fn restore_disk(
    profile: String,
    state: State<'_, AppState>,
) -> Answer<Option<RestoreDiskView>> {
    let service = service(&state)?;
    blocking(move || service.restore_disk(&profile).map_err(|error| error.view())).await
}

#[tauri::command]
pub async fn run_restore(
    request: RestoreArgs,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<JobReport> {
    let service = service(&state)?;
    let request = RestoreRequest::from(request);
    blocking(move || {
        service
            .restore(&request, &PageEvents(app))
            .map_err(|error| error.view())
    })
    .await
}

#[tauri::command]
pub async fn cancel_job(state: State<'_, AppState>) -> Answer<()> {
    service(&state)?.cancel();
    Ok(())
}

/// Opens a folder in the file manager (`ss-platform`).
async fn open_folder(
    state: State<'_, AppState>,
    profile: Option<String>,
    saves: bool,
) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || {
        let folder = service
            .folder_to_open(profile.as_deref(), saves)
            .map_err(|error| error.view())?;
        if !folder.is_dir() {
            return Err(failure(
                "folderNotFound",
                &format!("{} does not exist", folder.display()),
            ));
        }
        service
            .open_folder(profile.as_deref(), saves)
            .map(drop)
            .map_err(|error| error.view())
    })
    .await
}

#[tauri::command]
pub async fn open_backup_folder(profile: Option<String>, state: State<'_, AppState>) -> Answer<()> {
    open_folder(state, profile, false).await
}

#[tauri::command]
pub async fn open_save_folder(profile: String, state: State<'_, AppState>) -> Answer<()> {
    open_folder(state, Some(profile), true).await
}

/// "Load from ZIP...": the system file picker, starting in the profile's
/// backup folder. `None` when the user cancels.
#[tauri::command]
pub async fn pick_zip(
    profile: Option<String>,
    title: String,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<Option<String>> {
    let start = service(&state)?.backup_folder(profile.as_deref());
    let app = window.app_handle().clone();
    blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .set_directory(start)
            .add_filter("ZIP", &["zip"])
            .blocking_pick_file();
        Ok(picked
            .and_then(|path| path.into_path().ok())
            .map(|path| path.display().to_string()))
    })
    .await
}

/// "Select Save Folder": the system folder picker, starting at `start`
/// when it is a folder. `None` when the user cancels.
#[tauri::command]
pub async fn pick_folder(
    title: String,
    start: Option<String>,
    window: WebviewWindow,
) -> Answer<Option<String>> {
    let app = window.app_handle().clone();
    blocking(move || {
        let mut picker = app.dialog().file().set_parent(&window).set_title(title);
        if let Some(start) = start.map(PathBuf::from).filter(|dir| dir.is_dir()) {
            picker = picker.set_directory(start);
        }
        Ok(picker
            .blocking_pick_folder()
            .and_then(|path| path.into_path().ok())
            .map(|path| path.display().to_string()))
    })
    .await
}

/// Something was dropped on the window: what is it?
#[tauri::command]
pub async fn identify_drop(drop: DropArgs, state: State<'_, AppState>) -> Answer<DropView> {
    let service = service(&state)?;
    blocking(move || {
        let payload = drop_payload::payload(drop);
        Ok(service.identify_drop(&payload, service.steam_path().as_deref()))
    })
    .await
}

/// The save-folder search for a dropped game (`ss-detect`, seconds of
/// reading; `cancel_job` stops it).
#[tauri::command]
pub async fn detect_save_paths(
    request: GameRequest,
    state: State<'_, AppState>,
) -> Answer<Detection> {
    let service = service(&state)?;
    blocking(move || {
        service
            .detect_save_paths(&request, service.steam_path().as_deref())
            .map_err(|error| error.view())
    })
    .await
}

/// "New Profile": the cleaned name, or why it cannot be used.
#[tauri::command]
pub async fn check_new_profile_name(name: String, state: State<'_, AppState>) -> Answer<String> {
    let service = service(&state)?;
    blocking(move || {
        service
            .check_new_profile_name(&name)
            .map_err(|error| error.view())
    })
    .await
}

/// Saves a new profile (or overwrites one); returns its id.
#[tauri::command]
pub async fn create_profile(profile: NewProfile, state: State<'_, AppState>) -> Answer<String> {
    let service = service(&state)?;
    let answer = blocking(move || {
        service
            .create_profile(&profile)
            .map_err(|error| error.view())
    })
    .await;
    state.background.reload();
    answer
}

/// Saves the profiles of the emulator games picked in the game list.
#[tauri::command]
pub async fn create_emulator_profiles(
    request: EmulatorProfiles,
    state: State<'_, AppState>,
) -> Answer<EmulatorProfilesAdded> {
    let service = service(&state)?;
    let answer = blocking(move || {
        service
            .create_emulator_profiles(&request)
            .map_err(|error| error.view())
    })
    .await;
    state.background.reload();
    answer
}

/// The ROM folder chosen for an emulator that saves next to the ROMs: its
/// saves there (read off the UI thread), or the question again.
#[tauri::command]
pub async fn emulator_rom_folder(
    request: RomFolderRequest,
    state: State<'_, AppState>,
) -> Answer<DropView> {
    let service = service(&state)?;
    blocking(move || {
        service
            .emulator_rom_folder(&request)
            .map_err(|error| error.view())
    })
    .await
}

/// "Forget" next to the ROM folder under the game list: what the next drop
/// shows without it.
#[tauri::command]
pub async fn forget_rom_folder(
    request: ForgetRomFolder,
    state: State<'_, AppState>,
) -> Answer<DropView> {
    let service = service(&state)?;
    blocking(move || {
        service
            .forget_rom_folder(&request)
            .map_err(|error| error.view())
    })
    .await
}

/// "Edit Profile": the values to show.
#[tauri::command]
pub async fn profile_for_edit(
    profile: String,
    state: State<'_, AppState>,
) -> Answer<ProfileEditView> {
    let service = service(&state)?;
    blocking(move || {
        service
            .profile_for_edit(&profile)
            .map_err(|error| error.view())
    })
    .await
}

/// "Edit Profile" > Save; returns the saved name.
#[tauri::command]
pub async fn update_profile(
    edit: ProfileEdit,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<String> {
    let service = service(&state)?;
    let answer =
        blocking(move || service.update_profile(&edit).map_err(|error| error.view())).await;
    state.background.reload();
    // A shortcut follows a profile that got another name.
    crate::controller::follow_settings(&app);
    answer
}

/// The profiles deleted together, and the ones that could not be.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesDeleted {
    deleted: Vec<ProfileDeleted>,
    failed: Vec<ErrorView>,
}

/// Deletes profiles and groups (a deleted group only lets its members go).
/// Backups are never deleted. One failure does not stop the others.
#[tauri::command]
pub async fn delete_profiles(
    profiles: Vec<String>,
    state: State<'_, AppState>,
) -> Answer<ProfilesDeleted> {
    let service = service(&state)?;
    let answer = blocking(move || {
        let mut result = ProfilesDeleted {
            deleted: Vec::new(),
            failed: Vec::new(),
        };
        for profile in &profiles {
            match service.delete_profile(profile) {
                Ok(deleted) => result.deleted.push(deleted),
                Err(error) => result.failed.push(error.view()),
            }
        }
        Ok(result)
    })
    .await;
    state.background.reload();
    answer
}

/// Saves a profile note; an empty text removes it.
#[tauri::command]
pub async fn set_note(profile: String, text: String, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || {
        service
            .set_note(&profile, &text)
            .map_err(|error| error.view())
    })
    .await
}

/// The values of the group dialog; no group = a new one.
#[tauri::command]
pub async fn group_for_edit(
    group: Option<String>,
    state: State<'_, AppState>,
) -> Answer<GroupEditView> {
    let service = service(&state)?;
    blocking(move || {
        service
            .group_for_edit(group.as_deref())
            .map_err(|error| error.view())
    })
    .await
}

/// Creates a group and returns its id.
#[tauri::command]
pub async fn create_group(group: NewGroup, state: State<'_, AppState>) -> Answer<String> {
    let service = service(&state)?;
    let answer = blocking(move || service.add_group(&group).map_err(|error| error.view())).await;
    state.background.reload();
    answer
}

/// Saves a group and returns its name.
#[tauri::command]
pub async fn update_group(
    edit: GroupEdit,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Answer<String> {
    let service = service(&state)?;
    let answer = blocking(move || service.update_group(&edit).map_err(|error| error.view())).await;
    state.background.reload();
    crate::controller::follow_settings(&app);
    answer
}

/// Puts the backup shortcut on the desktop (with a sandbox: in its
/// `Desktop` folder) and returns its path.
#[tauri::command]
pub async fn create_backup_shortcut(
    profile: String,
    description: String,
    state: State<'_, AppState>,
) -> Answer<String> {
    let service = service(&state)?;
    blocking(move || {
        let request = ShortcutRequest {
            description: Some(description),
            ..ShortcutRequest::default()
        };
        service
            .create_backup_shortcut(&profile, &request)
            .map(|path| path.display().to_string())
            .map_err(|error| error.view())
    })
    .await
}

/// The line to paste into Playnite.
#[tauri::command]
pub async fn playnite_script(profile: String, state: State<'_, AppState>) -> Answer<String> {
    let service = service(&state)?;
    blocking(move || {
        service
            .playnite_script(&profile, None)
            .map_err(|error| error.view())
    })
    .await
}

/// Writes the Heroic script and returns its path.
#[tauri::command]
pub async fn heroic_script(profile: String, state: State<'_, AppState>) -> Answer<String> {
    let service = service(&state)?;
    blocking(move || {
        service
            .write_heroic_script(&profile, None)
            .map(|path| path.display().to_string())
            .map_err(|error| error.view())
    })
    .await
}

#[tauri::command]
pub async fn open_scripts_folder(state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    blocking(move || service.open_scripts_folder().map_err(|error| error.view())).await
}

/// The translated names of the file kinds in the icon picker.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconFilterNames {
    sources: String,
    images: String,
    programs: String,
    all: String,
}

/// "Change Icon...": the system file picker with the 3.x file kinds.
/// `None` when the user cancels.
#[tauri::command]
pub async fn pick_icon(
    title: String,
    filters: IconFilterNames,
    window: WebviewWindow,
) -> Answer<Option<String>> {
    const IMAGES: [&str; 7] = ["png", "jpg", "jpeg", "bmp", "webp", "ico", "svg"];
    const PROGRAMS: &[&str] = if cfg!(windows) {
        &["exe", "dll", "lnk", "ico"]
    } else {
        &["AppImage", "desktop", "exe", "ico"]
    };
    let app = window.app_handle().clone();
    blocking(move || {
        let sources = [&IMAGES[..], PROGRAMS].concat();
        Ok(app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .add_filter(filters.sources, &sources)
            .add_filter(filters.images, &IMAGES)
            .add_filter(filters.programs, PROGRAMS)
            .add_filter(filters.all, &["*"])
            .blocking_pick_file()
            .and_then(|path| path.into_path().ok())
            .map(|path| path.display().to_string()))
    })
    .await
}

/// The picked icon as PNG bytes, before it is saved.
#[tauri::command]
pub async fn icon_preview(path: String, size: u32, state: State<'_, AppState>) -> Answer<Response> {
    let service = service(&state)?;
    blocking(move || {
        service
            .icon_preview(Path::new(&path), size)
            .map(Response::new)
            .map_err(|error| error.view())
    })
    .await
}

/// The settings panel: the values to show.
#[tauri::command]
pub async fn settings_for_edit(state: State<'_, AppState>) -> Answer<SettingsView> {
    Ok(service(&state)?.settings_for_edit())
}

/// The settings panel > Save. `true`: the configuration moved with the
/// backup folder (portable mode) and SaveState has to start again.
#[tauri::command]
pub async fn update_settings(edit: SettingsEdit, state: State<'_, AppState>) -> Answer<bool> {
    let service = service(&state)?;
    let answer = blocking(move || {
        service
            .update_settings(&edit)
            .map_err(|error| error.view())?;
        Ok(service.restart_needed())
    })
    .await;
    state.background.reload();
    answer
}

/// The language selector: used at the next start.
#[tauri::command]
pub async fn set_language(code: String, state: State<'_, AppState>) -> Answer<()> {
    service(&state)?
        .set_language(&code)
        .map_err(|error| error.view())
}

/// "Minimize to tray on close" alone, from the profile editor.
#[tauri::command]
pub async fn set_minimize_to_tray(on: bool, state: State<'_, AppState>) -> Answer<()> {
    let service = service(&state)?;
    let answer = blocking(move || {
        service
            .set_minimize_to_tray(on)
            .map_err(|error| error.view())
    })
    .await;
    state.background.reload();
    answer
}

/// The running programs the user can pick as the game.
#[tauri::command]
pub async fn running_programs() -> Answer<Vec<String>> {
    blocking(|| {
        ss_service::pickable_programs(&SystemProcesses::new()).map_err(|error| error.view())
    })
    .await
}

/// Whether "Sync backups online" can work now.
#[tauri::command]
pub async fn online_sync(state: State<'_, AppState>) -> Answer<OnlineSyncView> {
    let service = service(&state)?;
    blocking(move || service.online_sync().map_err(|error| error.view())).await
}

/// Whether this SaveState makes the automatic backups.
#[tauri::command]
pub async fn auto_backup_state(state: State<'_, AppState>) -> Answer<RunnerState> {
    Ok(state.background.state())
}

/// The words of the tray menu, in the user's language.
#[tauri::command]
pub async fn set_tray_words(show: String, exit: String, state: State<'_, AppState>) -> Answer<()> {
    state.tray.set_words(&show, &exit);
    Ok(())
}

/// "Start with the system" as it is now.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutostartState {
    /// `None`: this system has no such entry, or it cannot be read.
    view: Option<AutostartView>,
    /// Why there is no `view`, or why it can only be looked at (a sandbox).
    problem: Option<ErrorView>,
}

#[tauri::command]
pub async fn autostart_state(state: State<'_, AppState>) -> Answer<AutostartState> {
    let service = service(&state)?;
    blocking(move || {
        let read = || {
            let entry = ss_service::system_autostart()?;
            let view = service.autostart_status(entry.as_ref(), None)?;
            Ok((view, service.check_autostart(entry.as_ref()).err()))
        };
        Ok(match read() {
            Ok((view, problem)) => AutostartState {
                view: Some(view),
                problem: problem.map(|error| error.quiet_view()),
            },
            Err(error) => {
                let error: ServiceError = error;
                AutostartState {
                    view: None,
                    problem: Some(error.quiet_view()),
                }
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn set_autostart(on: bool, state: State<'_, AppState>) -> Answer<AutostartView> {
    let service = service(&state)?;
    blocking(move || {
        ss_service::system_autostart()
            .map_err(ServiceError::from)
            .and_then(|entry| service.set_autostart(entry.as_ref(), on, None))
            .map_err(|error| error.view())
    })
    .await
}

/// A notification with words of the page.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastArgs {
    /// The green or red mark; missing = plain information.
    ok: Option<bool>,
    title: String,
    message: String,
    /// The profile it is about, for its icon.
    game: Option<Game>,
    duration_ms: Option<u32>,
}

/// A notification in the corner of the screen (backup done or failed).
#[tauri::command]
pub async fn show_toast(content: ToastArgs, app: AppHandle) -> Answer<()> {
    let notice = Notice::Message {
        ok: content.ok,
        title: content.title,
        message: content.message,
    };
    let duration = content.duration_ms.unwrap_or(toast::DURATION_MS);
    toast::show(&app, notice, content.game, duration, None);
    Ok(())
}

/// A notification page asks what to show.
#[tauri::command]
pub async fn toast_content(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<Option<ToastContent>> {
    Ok(state.toasts.content(window.label()))
}

/// A notification page is drawn, `height` tall.
#[tauri::command]
pub async fn toast_ready(height: f64, window: WebviewWindow) -> Answer<()> {
    toast::ready(window.app_handle(), window.label(), height);
    Ok(())
}

/// The words of a notification, for the desktop's own ones (Wayland).
#[tauri::command]
pub async fn toast_native(
    title: String,
    body: String,
    duration_ms: u32,
    window: WebviewWindow,
) -> Answer<()> {
    toast::show_native(
        window.app_handle(),
        window.label(),
        title,
        body,
        duration_ms,
    );
    Ok(())
}
