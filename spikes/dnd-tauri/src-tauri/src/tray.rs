//! Minimal tray icon: show windows, test toast, quit.

use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Mostra finestre", true, None::<&str>)?;
    let toast = MenuItem::with_id(app, "toast", "Notifica di prova", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Esci", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &toast, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("SaveState 4.0 · prototipo drag & drop")
        .menu(&menu)
        // Left click opens the windows, right click opens the menu (as in SaveState 3.x).
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => crate::show_test_windows(app),
            "toast" => crate::toast::spawn(app, "Notifica di prova", "Dal menu del tray"),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::show_test_windows(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
