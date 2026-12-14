//! Custom notification (3.x `NotificationPopup`): a borderless, transparent
//! window that stays on top without taking the focus, in the bottom-right
//! corner, 15 px from the edge. New ones stack upwards. The page
//! (`ui/toast.html`) draws the card and closes itself after 12 seconds.

use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::AppState;

/// Card 370 px (3.x) plus 15 px around it for the shadow: the card ends
/// 15 px from the screen edge, as in 3.x.
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 130.0;
const LABEL_PREFIX: &str = "toast-";

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// What the card shows. The page sends it already translated.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastContent {
    /// `success` or `error`.
    pub kind: String,
    pub title: String,
    pub message: String,
    /// `dark` or `light`.
    pub theme: String,
}

/// Creates the window. Called from an async command only (see `commands`).
pub fn show(app: &AppHandle, content: &ToastContent) -> tauri::Result<()> {
    let label = format!("{LABEL_PREFIX}{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let open = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with(LABEL_PREFIX))
        .count();
    // Work area = screen minus the taskbar, in physical pixels.
    let Some(monitor) = app.primary_monitor()? else {
        return Ok(());
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let right = (f64::from(area.position.x) + f64::from(area.size.width)) / scale;
    let bottom = (f64::from(area.position.y) + f64::from(area.size.height)) / scale;
    let slot = f64::from(u32::try_from(open).unwrap_or(0) + 1);
    let x = right - WIDTH;
    let y = bottom - HEIGHT * slot;

    // The page reads its content from window.saveStateToast, set before any script.
    let json = serde_json::to_string(content).unwrap_or_else(|_| "{}".into());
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
        .initialization_script(format!("window.saveStateToast = {json};"))
        .build()?;
    Ok(())
}
