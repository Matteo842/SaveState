//! The window opens where it was closed, with the same size (decision 2 in
//! `docs/rust-rewrite/08-ui-ux.md` §20). 3.x always opened at 650,250.
//! If the saved place is on no screen any more, the window is centered.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, Window};

use crate::{MIN_HEIGHT, MIN_WIDTH};

/// In the configuration folder; only the 4.0 window reads it.
pub const FILE_NAME: &str = "gui_window.json";

/// Logical pixels (the same numbers at every screen scale).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The saved geometry, when it is readable and still fits on a screen.
pub fn load<R: Runtime>(app: &AppHandle<R>, file: &Path) -> Option<Geometry> {
    let text = std::fs::read_to_string(file).ok()?;
    let geometry: Geometry = serde_json::from_str(&text).ok()?;
    let geometry = Geometry {
        width: geometry.width.max(MIN_WIDTH),
        height: geometry.height.max(MIN_HEIGHT),
        ..geometry
    };
    let monitors = app.available_monitors().ok()?;
    let visible = monitors.iter().any(|monitor| {
        let scale = monitor.scale_factor();
        let area = monitor.work_area();
        let left = f64::from(area.position.x) / scale;
        let top = f64::from(area.position.y) / scale;
        let right = left + f64::from(area.size.width) / scale;
        let bottom = top + f64::from(area.size.height) / scale;
        // The title bar (top 36 px) must be reachable to move the window.
        geometry.x + 100.0 <= right
            && geometry.x + geometry.width - 100.0 >= left
            && geometry.y >= top - 1.0
            && geometry.y + 36.0 <= bottom
    });
    visible.then_some(geometry)
}

/// Whether a window at this place is fully on one screen.
pub fn fits_on_a_monitor<R: Runtime>(
    window: &tauri::WebviewWindow<R>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> bool {
    window.available_monitors().is_ok_and(|monitors| {
        monitors.iter().any(|monitor| {
            let scale = monitor.scale_factor();
            let area = monitor.work_area();
            let left = f64::from(area.position.x) / scale;
            let top = f64::from(area.position.y) / scale;
            x >= left
                && y >= top
                && x + width <= left + f64::from(area.size.width) / scale
                && y + height <= top + f64::from(area.size.height) / scale
        })
    })
}

/// Saves where the window is now. Errors are ignored: at worst the window
/// opens at the default place next time.
pub fn save<R: Runtime>(window: &Window<R>, file: &Path) {
    let Ok(scale) = window.scale_factor() else {
        return;
    };
    let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    let geometry = Geometry {
        x: f64::from(position.x) / scale,
        y: f64::from(position.y) / scale,
        width: f64::from(size.width) / scale,
        height: f64::from(size.height) / scale,
    };
    if let Ok(text) = serde_json::to_string_pretty(&geometry) {
        let _ = std::fs::write(file, text);
    }
}
