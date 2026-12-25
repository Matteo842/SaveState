//! The icon in the notification area (3.x `TrayIconManager`): a left click
//! shows the window, the menu has "Show SaveState" and "Exit". It is there
//! while SaveState runs, so a window hidden by "Minimize to tray on close",
//! by automatic backup or by `--minimized` can always be reached.
//!
//! The page sends the words of the menu once it knows the language; until
//! then they are English.

use std::sync::{Mutex, PoisonError};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::{AppState, ask_or_quit, show_main_window};

const SHOW: &str = "show";
const EXIT: &str = "exit";

#[derive(Default)]
pub struct Tray {
    /// Set when the icon was made.
    items: Mutex<Option<(MenuItem<Wry>, MenuItem<Wry>)>>,
}

impl Tray {
    /// Whether the user can get a hidden window back: the icon was made and
    /// the desktop shows it.
    pub fn is_usable(&self) -> bool {
        let made = self
            .items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some();
        made && ss_platform::tray::is_available()
    }

    pub fn set_words(&self, show: &str, exit: &str) {
        let items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((show_item, exit_item)) = items.as_ref() {
            let _ = show_item.set_text(show);
            let _ = exit_item.set_text(exit);
        }
    }
}

/// Makes the icon. An error only means there is no tray.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, SHOW, "Show SaveState", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, EXIT, "Exit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &exit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .title("SaveState")
        .tooltip("SaveState")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW => show_main_window(app),
            EXIT => ask_or_quit(app, "Exit in the menu of the tray"),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    let state = app.state::<AppState>();
    *state
        .tray
        .items
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((show, exit));
    Ok(())
}
