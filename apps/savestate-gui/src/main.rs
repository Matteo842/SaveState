//! SaveState 4.0 window (Tauri 2). This program only opens the window and
//! passes the page's calls to `ss-service`; the page itself is React
//! (`ui/`). What 3.x did in `main.py` (single instance, start-up) is here:
//! `--backup "<profile>"` (desktop shortcuts, Playnite and Heroic scripts)
//! runs without a window, shows its result and exits; otherwise the single
//! instance of `ss-service` (no plugin) decides whether this start opens
//! the window. `--minimized` (start with the system) opens it hidden in the
//! tray.
//!
//! A development build runs only on a sandbox, a copy of the configuration
//! made by `make-sandbox`: see [`place`]. Without it the page shows why and
//! nothing is read or written.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod background;
mod cloud;
mod commands;
mod controller;
mod drop_payload;
mod games;
mod handover;
mod icon_protocol;
mod milestones;
mod place;
mod startup;
mod theme;
mod toast;
mod tray;
mod updates;
#[cfg(windows)]
mod webview2_files;
#[cfg(windows)]
mod webview2_missing;
mod window_state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ss_service::{
    AppService, Env, ErrorView, InstanceListener, InstanceMessage, InstanceServer, InstanceStart,
    ShortcutBackupView, ss_log,
};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder, Window, WindowEvent,
};

use crate::background::Background;
use crate::place::Place;
use crate::toast::{Game, Notice, Toasts};
use crate::tray::Tray;

pub const MAIN_LABEL: &str = "main";

/// 3.x: `setGeometry(650, 250, 720, 600)` and `setMinimumSize(720, 600)`.
pub const MIN_WIDTH: f64 = 720.0;
pub const MIN_HEIGHT: f64 = 600.0;
pub const FIRST_X: f64 = 650.0;
pub const FIRST_Y: f64 = 250.0;

/// Shared by every command.
pub struct AppState {
    /// The service, or why it could not start (shown by the page).
    pub service: Result<Arc<AppService>, ErrorView>,
    /// The computer as the configuration sees it (the pretended one of the
    /// sandbox).
    pub env: Env,
    /// The channel other starts of SaveState talk to.
    pub instance: Mutex<Option<InstanceServer>>,
    /// No question of the start is open any more.
    pub ready: AtomicBool,
    /// The page has something that would be lost at the end (the editor of
    /// a theme): it asks before.
    pub unsaved: AtomicBool,
    /// WebView2 data folder: every window must use the same one.
    pub webview_data_dir: PathBuf,
    /// Where the window position and size are remembered.
    pub window_state_file: Option<PathBuf>,
    pub started: Instant,
    /// `--exit-when-ready`: quit once the window is shown (start-up timing).
    pub exit_when_ready: bool,
    /// `--minimized`, until the page is ready for the first time.
    pub start_minimized: AtomicBool,
    pub background: Background,
    pub controller: controller::Controller,
    pub toasts: Toasts,
    pub tray: Tray,
    pub google_sign_in: cloud::GoogleSignIn,
    pub searches: games::Searches,
    pub updates: updates::Updates,
    /// A `--backup` process: end with this code after the notification.
    pub exit_after_toasts: Option<i32>,
    quitting: AtomicBool,
}

impl AppState {
    fn new(place: Place, args: &args::Args) -> Self {
        let service = open_service(&place).map(Arc::new);
        Self {
            webview_data_dir: place.webview_data_dir(),
            window_state_file: service
                .as_ref()
                .ok()
                .map(|service| service.config_folder().join(window_state::FILE_NAME)),
            env: place.env,
            instance: Mutex::new(None),
            ready: AtomicBool::new(false),
            unsaved: AtomicBool::new(false),
            service,
            started: Instant::now(),
            exit_when_ready: args.exit_when_ready,
            start_minimized: AtomicBool::new(false),
            background: Background::default(),
            controller: controller::Controller::default(),
            toasts: Toasts::default(),
            tray: Tray::default(),
            google_sign_in: cloud::GoogleSignIn::default(),
            searches: games::Searches::default(),
            updates: updates::Updates::default(),
            exit_after_toasts: None,
            quitting: AtomicBool::new(false),
        }
    }
}

fn open_service(place: &Place) -> Result<AppService, ErrorView> {
    let sandbox = place.sandbox.as_ref().map_err(Clone::clone)?.as_deref();
    // The log has no file before the configuration is open.
    let imported = match sandbox {
        None => ss_service::import_store_configuration(&place.env),
        Some(_) => Ok(None),
    };
    let service = AppService::open_in(place.env.clone(), sandbox).map_err(|error| error.view())?;
    match imported {
        Ok(None) => {}
        Ok(Some(from)) => tracing::info!(
            "Configuration of the Microsoft Store's 2.6.0 copied from {}",
            from.display()
        ),
        Err(error) => {
            tracing::error!("The configuration of the Store's 2.6.0 was not copied: {error}");
        }
    }
    if let Some(root) = sandbox {
        tracing::info!(
            "Sandbox, nothing outside is written: {}",
            root.display().to_string().trim_start_matches(r"\\?\")
        );
    }
    Ok(service)
}

/// The window has the color of the theme before the page is drawn.
fn background_color(state: &AppState) -> tauri::window::Color {
    match &state.service {
        Ok(service) => theme::window_color(service),
        Err(_) => theme::DARK,
    }
}

fn create_main_window(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let saved = state
        .window_state_file
        .as_deref()
        .and_then(|file| window_state::load(app, file));
    let (x, y, width, height) = saved
        .map_or((FIRST_X, FIRST_Y, MIN_WIDTH, MIN_HEIGHT), |geometry| {
            (geometry.x, geometry.y, geometry.width, geometry.height)
        });
    let builder = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .title("SaveState")
        .inner_size(width, height)
        .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
        .position(x, y)
        // Our own title bar, as 3.x (frameless window, no maximize).
        .decorations(false)
        .maximizable(false)
        .resizable(true)
        // Hidden until the page is drawn, list and icons too (`window_ready`).
        .visible(false)
        // Seen for a moment around the page, for example while resizing.
        .background_color(background_color(&state))
        .data_directory(state.webview_data_dir.clone());
    #[cfg(windows)]
    let builder = builder
        // Drops are read by the page (HTML5), the file paths come from
        // WebView2: the hybrid handler of phase 0 (also gets dragged links).
        .disable_drag_drop_handler();
    let window = builder.build()?;
    #[cfg(windows)]
    webview2_files::install(&window)?;
    // On Windows a window without decorations is built with the frame size
    // added (734 x 607 instead of 720 x 600): set the sizes again.
    window.set_min_size(Some(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT)))?;
    window.set_size(LogicalSize::new(width, height))?;
    if saved.is_none() {
        // First start (or the saved screen is gone): 3.x position if it fits
        // on the screen, else the center.
        if !window_state::fits_on_a_monitor(&window, FIRST_X, FIRST_Y, MIN_WIDTH, MIN_HEIGHT) {
            window.center()?;
        }
    }
    Ok(())
}

/// Brings the main window to the front (a second start, as 3.x `show`).
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        if !window.is_visible().unwrap_or(true) {
            tracing::info!("The window is shown again");
        }
        let _ = window.unminimize();
        let _ = window.show();
        app.state::<AppState>().controller.set_hidden(app, false);
        let _ = window.set_focus();
    }
}

/// A message from another SaveState process (see `ss_service::launch`).
fn on_instance_message(app: &AppHandle, line: &str) {
    let Some(message) = InstanceMessage::parse(line) else {
        return;
    };
    if message.shows_window() {
        tracing::info!("SaveState was started a second time: this window comes to the front");
        show_main_window(app);
    }
    if let InstanceMessage::BackupFinished(result) = message {
        show_shortcut_result(app, &result);
        // The page reads the list again.
        let _ = app.emit("shortcut-backup-finished", result);
    }
}

/// The notification of a `--backup` run (`ShortcutBackupView` as JSON).
fn show_shortcut_result(app: &AppHandle, result: &serde_json::Value) {
    let state = app.state::<AppState>();
    let game = result
        .get("profile")
        .and_then(serde_json::Value::as_str)
        .and_then(|name| state.service.as_ref().ok()?.notice_profile(name))
        .as_ref()
        .and_then(Game::of);
    let notice = Notice::Shortcut {
        result: result.clone(),
    };
    toast::show(app, notice, game, toast::DURATION_MS, None);
}

/// [`quit`], but the page asks first when something would be lost. Only
/// once: a page that does not answer cannot keep SaveState open.
pub fn ask_or_quit(app: &AppHandle, why: &'static str) {
    if app
        .state::<AppState>()
        .unsaved
        .swap(false, Ordering::SeqCst)
    {
        show_main_window(app);
        let _ = app.emit("close-asked", ());
    } else {
        quit(app, why);
    }
}

/// Ends SaveState ("Exit" of the tray menu, or closing the window when
/// nothing needs it): the scheduler and a running job stop first. `why`
/// goes to the log.
pub fn quit(app: &AppHandle, why: &'static str) {
    let state = app.state::<AppState>();
    if state.quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    tracing::info!("SaveState is closing: {why}");
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.hide();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        state.updates.forget_download();
        state.controller.stop();
        state.background.stop(state.service.as_deref().ok());
        milestones::end(why);
        ss_log::flush(Duration::from_secs(2));
        app.exit(0);
    });
}

/// The X of the main window: hidden in the tray when something needs
/// SaveState to go on (the setting, automatic backup, the periodic sync)
/// and the desktop has a tray; otherwise SaveState ends, so a window can
/// never be lost.
fn close_main_window(window: &Window, api: &tauri::CloseRequestApi) {
    let app = window.app_handle();
    let state = app.state::<AppState>();
    if let Some(file) = &state.window_state_file {
        window_state::save(window, file);
    }
    api.prevent_close();
    if state.updates.is_installing() {
        // The new program is starting; this one ends by itself, or stays
        // when that fails.
        return;
    }
    if !state.ready.load(Ordering::SeqCst) {
        // A question is open: hidden in the tray it could not be answered.
        quit(app, "the user closed the window at a question of the start");
        return;
    }
    let background = state
        .service
        .as_ref()
        .ok()
        .map(|service| service.background())
        .filter(|background| background.keeps_running() && state.tray.is_usable());
    match background {
        Some(background) => {
            tracing::info!(
                "The user closed the window: SaveState stays in the tray (setting: {}, automatic \
                 backup: {}, cloud sync by itself: {})",
                background.minimize_to_tray,
                background.auto_backup.len(),
                background.periodic_sync
            );
            let _ = window.hide();
            state.controller.set_hidden(app, true);
            // The page says why SaveState is still there.
            let _ = app.emit("hidden-to-tray", background);
        }
        None => ask_or_quit(app, "the user closed the window"),
    }
}

/// `--backup` without another SaveState: the notification of this process,
/// then the end. Without it (no `WebView2`, no screen) the result is
/// printed.
fn show_backup_result(place: Place, args: &args::Args, view: &ShortcutBackupView, code: i32) -> ! {
    // The backup is done: a message about WebView2 at every shortcut would
    // only be in the way.
    #[cfg(windows)]
    if webview2_missing::is_missing() {
        ss_log::flush(Duration::from_secs(2));
        std::process::exit(code);
    }
    let mut state = AppState::new(place, args);
    state.exit_after_toasts = Some(code);
    let result = serde_json::to_value(view).unwrap_or_default();
    let app = builder(state)
        .setup(move |app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || show_shortcut_result(&handle, &result));
            Ok(())
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => {
            app.run_return(|_, _| {});
        }
        Err(error) => tracing::error!("The notification could not open: {error}"),
    }
    ss_log::flush(Duration::from_secs(2));
    std::process::exit(code);
}

fn main() {
    let started = Instant::now();
    let args = args::parse(std::env::args_os().skip(1));
    let launch = ss_service::launch_args(std::env::args_os().skip(1));
    // The first thing: from here on a panic is in the log too.
    ss_log::start(if launch.backup.is_some() {
        "backup"
    } else {
        "window"
    });
    milestones::begin(started);
    let place = Place::of_this_start(args.config_dir.as_deref());
    if let Some(profile) = &launch.backup {
        // No window: back up, tell the open SaveState, exit 0 or 1.
        let run = ss_service::run_shortcut_backup(open_service(&place), &place.env, profile);
        if run.delivered {
            ss_log::flush(Duration::from_secs(2));
            std::process::exit(run.exit_code());
        }
        for line in ss_service::shortcut_summary(&run.view) {
            eprintln!("{line}");
        }
        show_backup_result(place, &args, &run.view, run.exit_code());
    }
    let forwarded: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let instance = match ss_service::start_instance(&place.env, &forwarded) {
        // The open SaveState comes to the front instead (and logs it: this
        // process has no log file yet).
        InstanceStart::Forwarded => return,
        InstanceStart::First(listener) => Some(listener),
        InstanceStart::Failed(error) => {
            tracing::warn!("SaveState runs without the single-instance channel: {error}");
            None
        }
    };
    milestones::phase("no other SaveState is open");
    #[cfg(windows)]
    if webview2_missing::is_missing() {
        webview2_missing::tell();
        ss_log::flush(Duration::from_secs(2));
        std::process::exit(1);
    }
    let mut state = AppState::new(place, &args);
    milestones::phase("configuration read");
    state.started = started;
    state.start_minimized = AtomicBool::new(launch.minimized);
    let result = builder(state)
        .setup(move |app| {
            start_window(app.handle(), instance)?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        tracing::error!("SaveState could not start: {error}");
        eprintln!("SaveState could not start: {error}");
        ss_log::flush(Duration::from_secs(2));
        std::process::exit(1);
    }
}

fn start_window(app: &AppHandle, instance: Option<InstanceListener>) -> tauri::Result<()> {
    milestones::phase("window system ready");
    if let Err(error) = tray::create(app) {
        tracing::warn!("SaveState runs without the tray icon: {error}");
    }
    milestones::phase("tray icon made");
    create_main_window(app)?;
    milestones::phase("window made, still hidden");
    if let Some(listener) = instance {
        handover::serve(app, listener);
    }
    Ok(())
}

/// What the window and a `--backup` notification share.
#[allow(clippy::too_many_lines, reason = "the list of the commands")]
fn builder(state: AppState) -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(icon_protocol::SCHEME, icon_protocol::handle)
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::window_ready,
            commands::app_info,
            milestones::start_phase,
            startup::startup_state,
            startup::startup_answer,
            startup::has_configuration,
            startup::startup_done,
            startup::quit_app,
            startup::restart_app,
            startup::switch_portable,
            startup::log_lines,
            startup::log_message,
            startup::open_log_folder,
            startup::set_developer_mode,
            updates::update_state,
            updates::update_check,
            updates::update_download,
            updates::update_cancel,
            updates::update_install,
            updates::is_busy,
            updates::update_skip,
            updates::open_web_page,
            commands::list_profiles,
            commands::list_backups,
            commands::set_favorite,
            commands::set_lock,
            commands::delete_backups,
            commands::set_theme,
            theme::user_themes,
            theme::pick_themes,
            theme::export_theme,
            theme::save_user_theme,
            theme::delete_user_theme,
            startup::set_unsaved,
            commands::run_backup,
            commands::preview_restore,
            commands::restore_disk,
            commands::run_restore,
            commands::cancel_job,
            commands::open_backup_folder,
            commands::open_save_folder,
            commands::pick_zip,
            commands::pick_folder,
            commands::identify_drop,
            commands::detect_save_paths,
            commands::check_new_profile_name,
            commands::create_profile,
            commands::create_emulator_profiles,
            commands::emulator_rom_folder,
            commands::forget_rom_folder,
            commands::profile_for_edit,
            commands::update_profile,
            commands::delete_profiles,
            commands::set_note,
            commands::group_for_edit,
            commands::create_group,
            commands::update_group,
            commands::create_backup_shortcut,
            commands::playnite_script,
            commands::heroic_script,
            commands::open_scripts_folder,
            commands::pick_icon,
            commands::icon_preview,
            commands::settings_for_edit,
            commands::update_settings,
            commands::set_language,
            commands::show_toast,
            commands::toast_content,
            commands::toast_ready,
            commands::toast_native,
            commands::set_tray_words,
            commands::auto_backup_state,
            commands::running_programs,
            commands::online_sync,
            commands::set_minimize_to_tray,
            commands::autostart_state,
            commands::set_autostart,
            controller::controller_state,
            controller::save_controller_settings,
            controller::show_window,
            cloud::cloud_setup,
            cloud::cloud_set_provider,
            cloud::cloud_test,
            cloud::cloud_save_setup,
            cloud::cloud_save_sync,
            cloud::cloud_local,
            cloud::cloud_folders,
            cloud::cloud_storage,
            cloud::cloud_sync,
            cloud::cloud_delete,
            cloud::cloud_auto_link,
            cloud::cloud_link_info,
            cloud::cloud_link,
            cloud::romm_games,
            cloud::romm_linked_game,
            cloud::romm_link,
            cloud::romm_platforms,
            cloud::romm_create_game,
            cloud::romm_new_game,
            cloud::cloud_google_login,
            cloud::cloud_google_paste,
            cloud::cloud_google_logout,
            cloud::pick_file,
            games::find_games,
            games::save_list,
            games::update_save_list,
            games::steam_cloud,
            games::stop_steam_cloud,
            games::steam_accounts,
            games::search_steam_game,
            games::minecraft_worlds,
            games::analyze_games,
            games::stop_analysis,
            games::create_profiles,
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_LABEL => {
                close_main_window(window, api);
            }
            WindowEvent::Focused(focused) if window.label() == MAIN_LABEL => {
                let state = window.state::<AppState>();
                state.controller.set_focused(window.app_handle(), *focused);
            }
            WindowEvent::Destroyed if window.label().starts_with(toast::LABEL_PREFIX) => {
                toast::closed(window.app_handle(), window.label());
            }
            _ => {}
        })
}
