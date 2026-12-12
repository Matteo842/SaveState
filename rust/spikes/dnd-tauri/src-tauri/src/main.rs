//! Phase 0 prototype for SaveState 4.0. Throwaway code: it only answers
//! "what does a drop deliver?" and checks tray, single instance and a custom toast.
//!
//! Two test windows are opened side by side:
//! - `native`: Tauri's native drop handler (file paths only);
//! - `html5`: native handler disabled, the page reads the HTML5 drop
//!   (`text/uri-list` for `steam://` links) and, on Windows, asks WebView2 for
//!   the real file paths (`postMessageWithAdditionalObjects`).
//!
//! Every drop is appended to `drop-results.jsonl` next to `src-tauri/`.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod startup;
mod toast;
mod tray;
#[cfg(windows)]
mod webview2_files;

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const NATIVE_LABEL: &str = "native";
pub const HTML5_LABEL: &str = "html5";

/// Shared state of the prototype.
pub struct AppState {
    /// `--exit-when-ready`: quit right after the first window is shown (startup measurements).
    exit_when_ready: bool,
    /// With `--exit-when-ready`, each window's startup time is appended here (next to the exe).
    startup_log_path: PathBuf,
    /// WebView2 user data folder. All webviews must use the same one.
    pub webview_data_dir: PathBuf,
    /// Where drop results are appended, one JSON object per line.
    log_path: PathBuf,
    /// Test case currently selected in the windows (shared by both).
    current_case: Mutex<String>,
}

#[derive(Serialize)]
struct ReadyInfo {
    /// Milliseconds from process creation to this call (None if the OS gave no start time).
    startup_ms: Option<u64>,
}

/// Called by each test window once its first frame is ready: shows the hidden window.
#[tauri::command]
fn window_ready(window: WebviewWindow, state: tauri::State<'_, AppState>) -> ReadyInfo {
    let startup_ms = startup::elapsed_since_process_start_ms();
    if let Err(err) = window.show() {
        eprintln!("cannot show window {}: {err}", window.label());
    }
    println!("window {} ready after {startup_ms:?} ms", window.label());
    if state.exit_when_ready {
        let line = format!("{} {}\n", window.label(), startup_ms.unwrap_or(0));
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&state.startup_log_path)
        {
            let _ = file.write_all(line.as_bytes());
        }
        // Leave the window on screen briefly so external tools can see it.
        let app = window.app_handle().clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            app.exit(0);
        });
    }
    ReadyInfo { startup_ms }
}

/// With `--exit-when-ready`: appends "<step> <ms since process creation>" to the startup log.
fn trace_startup(app: &AppHandle, step: &str) {
    let state = app.state::<AppState>();
    if !state.exit_when_ready {
        return;
    }
    let ms = startup::elapsed_since_process_start_ms().unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&state.startup_log_path)
    {
        let _ = writeln!(file, "  {step} {ms}");
    }
}

/// Appends one drop result to the log file.
#[tauri::command]
async fn record_drop(
    entry: serde_json::Value,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
    println!("{line}");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&state.log_path)
        .map_err(|e| format!("{}: {e}", state.log_path.display()))?;
    writeln!(file, "{line}").map_err(|e| e.to_string())
}

#[tauri::command]
fn get_case(state: tauri::State<'_, AppState>) -> String {
    lock(&state.current_case).clone()
}

/// Stores the selected test case and tells every window about it.
#[tauri::command]
fn set_case(case_id: String, app: AppHandle, state: tauri::State<'_, AppState>) {
    lock(&state.current_case).clone_from(&case_id);
    if let Err(err) = app.emit("case-changed", case_id) {
        eprintln!("cannot broadcast case: {err}");
    }
}

/// Async on purpose: a synchronous command that creates a window blocks Tauri's
/// command queue on Windows (found in this prototype: every later command hung).
#[tauri::command]
async fn show_test_toast(app: AppHandle) {
    toast::spawn(
        &app,
        "Backup completato",
        "Prototipo SaveState 4.0 · notifica personalizzata",
    );
}

#[tauri::command]
fn get_log_path(state: tauri::State<'_, AppState>) -> String {
    state.log_path.display().to_string()
}

/// Locks a mutex even if a previous holder panicked (the data is a plain string).
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Brings both test windows back from the tray and to the front.
pub fn show_test_windows(app: &AppHandle) {
    for label in [NATIVE_LABEL, HTML5_LABEL] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

fn create_test_window(
    app: &AppHandle,
    label: &str,
    title: &str,
    x: f64,
    data_dir: PathBuf,
) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(620.0, 780.0)
        .min_inner_size(420.0, 400.0)
        .position(x, 40.0)
        // Hidden until the page reports its first frame: no white flash.
        .visible(false)
        .data_directory(data_dir);
    if label == HTML5_LABEL {
        builder.disable_drag_drop_handler().build()
    } else {
        builder.build()
    }
}

fn main() {
    startup::mark_main_start();
    let exit_when_ready = std::env::args().any(|arg| arg == "--exit-when-ready");

    // Keep everything of the prototype out of AppData: WebView2 data next to the exe
    // (inside the ignored target/ folder), results next to src-tauri/.
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let webview_data_dir = exe_dir.join("spike-webview-data");
    let startup_log_path = exe_dir.join("startup-ms.txt");
    let log_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("drop-results.jsonl");

    let result = tauri::Builder::default()
        // Must be the first plugin: a second launch is forwarded here and then exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            show_test_windows(app);
            let body = if args.len() > 1 {
                format!("Argomenti: {}", args[1..].join(" "))
            } else {
                "Nessun argomento".to_string()
            };
            toast::spawn(app, "Seconda istanza intercettata", &body);
        }))
        .manage(AppState {
            exit_when_ready,
            startup_log_path,
            webview_data_dir: webview_data_dir.clone(),
            log_path,
            current_case: Mutex::new("lnk-game".to_string()),
        })
        .invoke_handler(tauri::generate_handler![
            window_ready,
            record_drop,
            get_case,
            set_case,
            show_test_toast,
            get_log_path
        ])
        .on_window_event(|window, event| {
            // Closing a test window hides it in the tray, like SaveState does.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && (window.label() == NATIVE_LABEL || window.label() == HTML5_LABEL)
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .on_page_load(|webview, payload| {
            let step = match payload.event() {
                tauri::webview::PageLoadEvent::Started => "page-started",
                tauri::webview::PageLoadEvent::Finished => "page-finished",
            };
            trace_startup(webview.app_handle(), &format!("{} {step}", webview.label()));
        })
        .setup(move |app| {
            let handle = app.handle();
            trace_startup(handle, "setup-start");
            create_test_window(
                handle,
                NATIVE_LABEL,
                "A · drop nativo Tauri",
                40.0,
                webview_data_dir.clone(),
            )?;
            trace_startup(handle, "native-window-built");
            let html5 = create_test_window(
                handle,
                HTML5_LABEL,
                "B · drop HTML5 + WebView2",
                680.0,
                webview_data_dir.clone(),
            )?;
            #[cfg(windows)]
            webview2_files::install(&html5)?;
            #[cfg(not(windows))]
            let _ = html5;
            trace_startup(handle, "html5-window-built");
            tray::create(handle)?;
            trace_startup(handle, "tray-built");
            Ok(())
        })
        .run(tauri::generate_context!());

    if let Err(err) = result {
        eprintln!("prototype failed: {err}");
        std::process::exit(1);
    }
}
