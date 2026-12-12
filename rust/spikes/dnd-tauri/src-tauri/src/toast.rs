//! Custom toast: a small borderless, transparent, always-on-top window in the
//! bottom-right corner of the primary monitor. New toasts stack upwards.

use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::AppState;

const WIDTH: f64 = 380.0;
const HEIGHT: f64 = 96.0;
const MARGIN: f64 = 12.0;
const LABEL_PREFIX: &str = "toast-";

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

#[derive(Serialize)]
struct ToastContent<'a> {
    title: &'a str,
    body: &'a str,
}

/// Creates the toast from a background task, never from the caller's thread:
/// creating a window inside a command or a window callback can block on Windows.
pub fn spawn(app: &AppHandle, title: &str, body: &str) {
    let app = app.clone();
    let (title, body) = (title.to_string(), body.to_string());
    tauri::async_runtime::spawn(async move {
        if let Err(err) = show(&app, &title, &body) {
            eprintln!("cannot show toast: {err}");
        }
    });
}

fn show(app: &AppHandle, title: &str, body: &str) -> tauri::Result<()> {
    let label = format!("{LABEL_PREFIX}{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let open_toasts = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with(LABEL_PREFIX))
        .count();

    // Work area = screen minus the taskbar. Coordinates are physical pixels.
    let Some(monitor) = app.primary_monitor()? else {
        return Ok(());
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let right = f64::from(area.position.x) + f64::from(area.size.width);
    let bottom = f64::from(area.position.y) + f64::from(area.size.height);
    let slot = f64::from(u32::try_from(open_toasts).unwrap_or(0) + 1);
    let x = (right / scale) - WIDTH - MARGIN;
    let y = (bottom / scale) - (HEIGHT + MARGIN) * slot;

    // The page reads its text from window.__TOAST__, set before any page script runs.
    let content = serde_json::to_string(&ToastContent { title, body }).unwrap_or_default();
    let data_dir = app.state::<AppState>().webview_data_dir.clone();

    WebviewWindowBuilder::new(app, &label, WebviewUrl::App("toast.html".into()))
        .title("SaveState")
        .inner_size(WIDTH, HEIGHT)
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Never take the focus away from a game.
        .focused(false)
        .focusable(false)
        .data_directory(data_dir)
        .initialization_script(format!("window.__TOAST__ = {content};"))
        .build()?;
    Ok(())
}
