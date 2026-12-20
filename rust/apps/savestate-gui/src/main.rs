//! SaveState 4.0 window (Tauri 2). This program only opens the window and
//! passes the page's calls to `ss-service`; the page itself is React
//! (`ui/`). What 3.x did in `main.py` (single instance, start-up) is here.
//!
//! Development safety: the program runs only on a sandbox, a copy of the
//! configuration made by `make-sandbox` (`--config-dir <sandbox>/config`,
//! with the `SAVESTATE-SANDBOX.txt` marker). Without it the page shows why
//! and nothing is read or written.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod commands;
mod drop_payload;
mod toast;
#[cfg(windows)]
mod webview2_files;
mod window_state;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ss_service::{AppService, ErrorView, Sandbox, ServiceConfig};
use tauri::{AppHandle, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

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
    /// WebView2 data folder: every window must use the same one.
    pub webview_data_dir: PathBuf,
    /// Where the window position and size are remembered.
    pub window_state_file: Option<PathBuf>,
    pub started: Instant,
    /// `--exit-when-ready`: quit once the window is shown (start-up timing).
    pub exit_when_ready: bool,
}

fn open_service(args: &args::Args) -> Result<(AppService, PathBuf), ErrorView> {
    let error = |code: &'static str, message: String| ErrorView {
        code,
        message,
        details: Vec::new(),
    };
    let Some(config_dir) = &args.config_dir else {
        return Err(error(
            "noConfigDir",
            "this development version starts only with --config-dir (a sandbox)".into(),
        ));
    };
    let Some(root) = Sandbox::find_for(config_dir) else {
        return Err(error(
            "noSandbox",
            format!(
                "{} is not inside a sandbox folder (no {} found)",
                config_dir.display(),
                ss_service::SANDBOX_MARKER_FILE_NAME
            ),
        ));
    };
    let service = AppService::open(ServiceConfig {
        config_dir: Some(config_dir.clone()),
        sandbox_root: Some(root.clone()),
    })
    .map_err(|error| error.view())?;
    Ok((service, root))
}

/// The folder of the running program (WebView2 data goes next to it when
/// there is no sandbox, never into `AppData`).
fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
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
        // Hidden until the page has painted its first frame: no white flash.
        .visible(false)
        .background_color(tauri::window::Color(0x1E, 0x1E, 0x1E, 0xFF))
        .data_directory(state.webview_data_dir.clone())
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

fn main() {
    let started = Instant::now();
    let args = args::parse(std::env::args_os().skip(1));
    let (service, sandbox_root) = match open_service(&args) {
        Ok((service, root)) => (Ok(Arc::new(service)), Some(root)),
        Err(error) => (Err(error), None),
    };
    let webview_data_dir = sandbox_root.as_ref().map_or_else(
        || exe_dir().join("webview-data"),
        |root| root.join("webview-data"),
    );
    let window_state_file = args
        .config_dir
        .as_ref()
        .filter(|_| service.is_ok())
        .map(|dir| dir.join(window_state::FILE_NAME));

    let result = tauri::Builder::default()
        // Must be the first plugin: a second start is passed here and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window(MAIN_LABEL) {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState {
            service,
            webview_data_dir,
            window_state_file,
            started,
            exit_when_ready: args.exit_when_ready,
        })
        .invoke_handler(tauri::generate_handler![
            commands::window_ready,
            commands::app_info,
            commands::list_profiles,
            commands::list_backups,
            commands::set_favorite,
            commands::set_lock,
            commands::delete_backups,
            commands::set_theme,
            commands::run_backup,
            commands::preview_restore,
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
            commands::profile_for_edit,
            commands::update_profile,
            commands::settings_for_edit,
            commands::update_settings,
            commands::set_language,
            commands::show_toast,
        ])
        .on_window_event(|window, event| {
            if window.label() == MAIN_LABEL
                && matches!(event, WindowEvent::CloseRequested { .. })
            {
                let state = window.state::<AppState>();
                if let Some(file) = &state.window_state_file {
                    window_state::save(window, file);
                }
                // The toasts go with the main window.
                window.app_handle().exit(0);
            }
        })
        .setup(|app| {
            create_main_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("SaveState could not start: {error}");
        std::process::exit(1);
    }
}
