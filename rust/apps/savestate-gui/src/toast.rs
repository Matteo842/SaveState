//! The notification window (3.x `NotificationPopup`): borderless,
//! transparent, always on top, never taking the focus from a game, in the
//! bottom-right corner. At most three are on screen, stacked upwards; more
//! wait for a free place. When one closes, those above it come down.
//!
//! This side owns the content and the place of each window. The page
//! (`ui/toast.html`) asks for its content, writes the words in the user's
//! language, says how tall its card is, and closes itself when its time is
//! over. So the same code serves the open window, SaveState hidden in the
//! tray and a `--backup` process with no other SaveState running.
//!
//! On Wayland a program cannot choose where its window goes: there the page
//! stays hidden and gives the finished text to the desktop's own
//! notifications.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ss_platform::notify::{Notification, is_wayland, send_native};
use ss_service::{ErrorView, NoticeProfile};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindowBuilder};

use crate::AppState;

pub const LABEL_PREFIX: &str = "toast-";
/// The content of a notification changed (the cloud row).
const CHANGED_EVENT: &str = "toast-changed";

/// 3.x `MAX_VISIBLE_NOTIFICATIONS`.
const MAX_OPEN: usize = 3;
/// The card is 370 px wide. Around it, inside the window, there is room for
/// the shadow: half the distance between two cards of 3.x (9 + 10 + 9 px).
const AROUND: f64 = 14.0;
const WIDTH: f64 = 370.0 + 2.0 * AROUND;
/// From the card to the edge of the screen in 3.x (15 + 9 px).
const FROM_EDGE: f64 = 24.0;
/// Far from every screen: where a notification waits for its page.
const OUT_OF_SIGHT: f64 = -20_000.0;
/// Until the page says how tall it is.
const FIRST_HEIGHT: f64 = 130.0;
/// A page that says nothing for this long is closed: it would keep its
/// place forever.
const READY_WITHIN: Duration = Duration::from_secs(20);

/// 3.x `DEFAULT_NOTIFICATION_DURATION_MS` and `AUTO_BACKUP_...`.
pub const DURATION_MS: u32 = 12_000;
pub const AUTO_BACKUP_DURATION_MS: u32 = 15_000;
/// Told once and never again: longer on screen than the others.
pub const SAVES_MISSING_DURATION_MS: u32 = 30_000;

/// What happened. The page picks the words.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Notice {
    /// Words the main page already wrote; without `ok` it is plain
    /// information (no mark).
    Message {
        ok: Option<bool>,
        title: String,
        message: String,
    },
    /// An automatic backup; `error`: it was not made.
    AutoBackup {
        profile: String,
        error: Option<Problem>,
        kept: Option<usize>,
        max_backups: Option<u32>,
    },
    /// Save folders that are not there any more, all found together.
    SavesMissing {
        /// Their whole drive is not there, since a week.
        drive_away: bool,
        profiles: Vec<MissingProfile>,
    },
    /// The backup was made but cannot go to the cloud.
    UploadFailed {
        profile: String,
        /// The `active_provider` value.
        provider: String,
        error: Problem,
    },
    /// A sync at start or a periodic one: how many backups went up, or why
    /// it could not run.
    Sync {
        provider: String,
        uploaded: usize,
        error: Option<Problem>,
    },
    /// The result of `--backup` (`ShortcutBackupView` as JSON).
    Shortcut { result: serde_json::Value },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingProfile {
    pub name: String,
    /// Some of its folders are still there.
    pub partly: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CloudState {
    Uploading,
    Synced,
    Failed,
}

/// The last line of an automatic backup that goes to the cloud.
#[derive(Debug, Clone, Serialize)]
pub struct CloudRow {
    state: CloudState,
    /// The `active_provider` value.
    provider: String,
}

/// The game whose icon is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub id: String,
    pub icon: String,
}

impl Game {
    pub fn of(profile: &NoticeProfile) -> Option<Self> {
        Some(Self {
            id: profile.id.clone(),
            icon: profile.icon.clone()?,
        })
    }
}

/// Everything one notification page needs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastContent {
    notice: Notice,
    game: Option<Game>,
    cloud: Option<CloudRow>,
    duration_ms: u32,
    /// `dark` or `light`, and the theme of each side.
    theme: String,
    theme_dark: String,
    theme_light: String,
    /// The language setting (`auto` or a code).
    language: String,
    /// Use the desktop's notifications (Wayland).
    native: bool,
}

struct Toast {
    content: ToastContent,
    /// The backup folder whose upload this notification follows.
    folder: Option<String>,
}

struct Open {
    label: String,
    toast: Toast,
    /// Set when the page is drawn.
    height: Option<f64>,
}

#[derive(Default)]
struct Inner {
    next: u32,
    /// From the bottom of the screen upwards.
    open: Vec<Open>,
    waiting: VecDeque<Toast>,
}

impl Inner {
    fn add(&mut self, toast: Toast) -> String {
        self.next += 1;
        let label = format!("{LABEL_PREFIX}{}", self.next);
        self.open.push(Open {
            label: label.clone(),
            toast,
            height: None,
        });
        label
    }
}

/// The notifications of this program. The lock is never held while a
/// window is asked for anything: that waits for the main thread.
#[derive(Default)]
pub struct Toasts {
    inner: Mutex<Inner>,
}

impl Toasts {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the page of this window shows.
    pub fn content(&self, label: &str) -> Option<ToastContent> {
        self.lock()
            .open
            .iter()
            .find(|open| open.label == label)
            .map(|open| open.toast.content.clone())
    }

    fn is_empty(&self) -> bool {
        let inner = self.lock();
        inner.open.is_empty() && inner.waiting.is_empty()
    }
}

/// Shows a notification, or puts it in the queue. Never call it from the
/// main thread on Windows: it creates a window.
pub fn show(
    app: &AppHandle,
    notice: Notice,
    game: Option<Game>,
    duration_ms: u32,
    folder: Option<String>,
) {
    let state = app.state::<AppState>();
    let info = state.service.as_ref().ok().map(|service| service.info());
    let (theme, theme_dark, theme_light, language) = info.map_or_else(
        || ("dark".into(), "dark".into(), "light".into(), "auto".into()),
        |info| (info.theme, info.theme_dark, info.theme_light, info.language),
    );
    let toast = Toast {
        content: ToastContent {
            notice,
            game,
            cloud: None,
            duration_ms: duration_ms.max(3000),
            theme,
            theme_dark,
            theme_light,
            language,
            native: is_wayland(&|name| std::env::var_os(name)),
        },
        folder,
    };
    let label = {
        let mut inner = state.toasts.lock();
        if inner.open.len() >= MAX_OPEN {
            inner.waiting.push_back(toast);
            return;
        }
        inner.add(toast)
    };
    open_window(app, &label);
}

fn open_window(app: &AppHandle, label: &str) {
    let data_dir = app.state::<AppState>().webview_data_dir.clone();
    let page = tauri::WebviewUrl::App("toast.html".into());
    let built = WebviewWindowBuilder::new(app, label, page)
        .title("SaveState")
        .inner_size(WIDTH, FIRST_HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Never take the focus away from a game.
        .focused(false)
        .focusable(false)
        // `ready` puts it in its place, with its height. On Windows it is
        // on screen from the start, but out of sight: `show()` would make it
        // the active window, and a controller would stop working in
        // SaveState until the notification is gone.
        .visible(cfg!(windows))
        .position(OUT_OF_SIGHT, OUT_OF_SIGHT)
        .data_directory(data_dir)
        .build();
    if let Err(error) = built {
        tracing::warn!("The notification window could not open: {error}");
        closed(app, label);
        return;
    }
    let (app, label) = (app.clone(), label.to_owned());
    std::thread::spawn(move || {
        std::thread::sleep(READY_WITHIN);
        let silent = app
            .state::<AppState>()
            .toasts
            .lock()
            .open
            .iter()
            .any(|open| open.label == label && open.height.is_none());
        if silent {
            tracing::warn!("The notification page did not answer");
            close(&app, &label);
        }
    });
}

/// The page is drawn (or changed its height): put it in its place.
pub fn ready(app: &AppHandle, label: &str, height: f64) {
    let first = {
        let state = app.state::<AppState>();
        let mut inner = state.toasts.lock();
        let Some(open) = inner.open.iter_mut().find(|open| open.label == label) else {
            return;
        };
        open.height.replace(height.clamp(40.0, 600.0)).is_none()
    };
    arrange(app);
    if first && let Some(window) = app.get_webview_window(label) {
        if !cfg!(windows) {
            let _ = window.show();
        }
        // Again now: some full screen games come to the front.
        let _ = window.set_always_on_top(true);
    }
}

/// The text for the desktop's own notifications; the window is not used.
pub fn show_native(app: &AppHandle, label: &str, title: String, body: String, timeout_ms: u32) {
    let note = Notification {
        title,
        body,
        icon: String::new(),
        timeout_ms,
    };
    if !send_native(&note) {
        tracing::warn!("Notification not shown: {}: {}", note.title, note.body);
    }
    close(app, label);
}

fn close(app: &AppHandle, label: &str) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}

/// A notification window is gone: the others come down and the next one in
/// the queue opens. Called on the main thread.
pub fn closed(app: &AppHandle, label: &str) {
    let state = app.state::<AppState>();
    let next = {
        let mut inner = state.toasts.lock();
        inner.open.retain(|open| open.label != label);
        inner.waiting.pop_front().map(|toast| inner.add(toast))
    };
    if state.toasts.is_empty()
        && let Some(code) = state.exit_after_toasts
    {
        app.exit(code);
        return;
    }
    let app = app.clone();
    // Not here: a window created inside a window event blocks on Windows.
    std::thread::spawn(move || {
        if let Some(label) = next {
            open_window(&app, &label);
        }
        arrange(&app);
    });
}

/// The cloud in use (the `active_provider` value).
pub fn provider(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    state
        .service
        .as_ref()
        .ok()
        .and_then(|service| service.online_sync().ok())
        .map_or_default(|view| view.provider)
}

/// The upload of these backup folders started or ended.
pub fn set_cloud(app: &AppHandle, folders: &[String], state: CloudState) {
    let app_state = app.state::<AppState>();
    let provider = provider(app);
    let changed: Vec<(String, ToastContent)> = {
        let mut inner = app_state.toasts.lock();
        let Inner { open, waiting, .. } = &mut *inner;
        let follows = |toast: &Toast| toast.folder.as_ref().is_some_and(|f| folders.contains(f));
        let row = CloudRow { state, provider };
        for toast in waiting.iter_mut().filter(|toast| follows(toast)) {
            toast.content.cloud = Some(row.clone());
        }
        open.iter_mut()
            .filter(|open| follows(&open.toast))
            .map(|open| {
                open.toast.content.cloud = Some(row.clone());
                (open.label.clone(), open.toast.content.clone())
            })
            .collect()
    };
    for (label, content) in changed {
        let _ = app.emit_to(&label, CHANGED_EVENT, content);
    }
}

/// Puts every drawn notification at its place.
fn arrange(app: &AppHandle) {
    let open: Vec<(String, f64)> = app
        .state::<AppState>()
        .toasts
        .lock()
        .open
        .iter()
        .filter_map(|open| Some((open.label.clone(), open.height?)))
        .collect();
    let Ok(Some(monitor)) = app.primary_monitor() else {
        return;
    };
    // Work area = screen minus the taskbar.
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let right = (f64::from(area.position.x) + f64::from(area.size.width)) / scale;
    let bottom = (f64::from(area.position.y) + f64::from(area.size.height)) / scale;
    let heights: Vec<f64> = open.iter().map(|(_, height)| *height).collect();
    for ((label, height), (x, y)) in open.iter().zip(places(right, bottom, &heights)) {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_size(LogicalSize::new(WIDTH, *height));
            let _ = window.set_position(LogicalPosition::new(x, y));
        }
    }
}

/// The top-left corner of each window, the first one at the bottom.
fn places(right: f64, bottom: f64, heights: &[f64]) -> Vec<(f64, f64)> {
    let x = right - FROM_EDGE + AROUND - WIDTH;
    let mut below = bottom - FROM_EDGE + AROUND;
    heights
        .iter()
        .map(|height| {
            below -= height;
            (x, below)
        })
        .collect()
}

impl From<&ErrorView> for Problem {
    fn from(error: &ErrorView) -> Self {
        Self {
            code: error.code.to_owned(),
            message: error.message.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close_to(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn cards_stack_upwards_with_the_3x_distances() {
        let heights = [128.0, 178.0];
        let places = places(1920.0, 1040.0, &heights);
        // The card ends 24 px from the right and from the bottom.
        let card_right = places[0].0 + WIDTH - AROUND;
        let card_bottom = places[0].1 + heights[0] - AROUND;
        assert!(close_to(card_right, 1896.0) && close_to(card_bottom, 1016.0));
        // 28 px between two cards.
        let first_top = places[0].1 + AROUND;
        let second_bottom = places[1].1 + heights[1] - AROUND;
        assert!(close_to(first_top - second_bottom, 28.0));
    }

    #[test]
    fn a_notice_is_tagged_for_the_page() {
        let notice = Notice::AutoBackup {
            profile: "Alpha".into(),
            error: None,
            kept: Some(2),
            max_backups: Some(5),
        };
        let json = serde_json::to_value(&notice).expect("json");
        assert_eq!(json["kind"], "autoBackup");
        assert_eq!(json["maxBackups"], 5);
    }
}
