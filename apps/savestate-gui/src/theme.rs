//! The themes, as the window sees them. The page knows what a theme is and
//! draws it (`ui/src/common/theme.ts`). Here are the color of the window
//! before the page is drawn, read from the same files so nothing flashes at
//! the start, and the commands for the themes of the user (`ss-service`
//! keeps their folder).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;
use ss_service::{AppService, PickedTheme, ThemeFile, ThemesInUse, read_picked_themes};
use tauri::window::Color;
use tauri::{Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::AppState;
use crate::commands::{Answer, blocking, service};

/// `--window-bg` of Dark and Light (`ui/src/common/themes.css`).
pub const DARK: Color = Color(0x1E, 0x1E, 0x1E, 0xFF);
const LIGHT: Color = Color(0xEC, 0xED, 0xF0, 0xFF);

/// The themes made of a file, the same ones the page has.
const FILES: [&str; 1] = [include_str!("../ui/src/themes/oled.json")];

#[derive(Deserialize)]
struct ThemeColors {
    id: String,
    base: String,
    #[serde(default)]
    colors: BTreeMap<String, Value>,
    /// Single variables, over the colors.
    #[serde(default)]
    details: BTreeMap<String, Value>,
}

impl ThemeColors {
    /// The background of the window, when the theme says it.
    fn window(&self) -> Option<Color> {
        let read = |value: Option<&Value>| hex(value?.as_str()?);
        read(self.details.get("widget-bg")).or_else(|| read(self.colors.get("window")))
    }
}

/// The theme in use, or the plain one of its side when it is not known.
pub fn window_color(service: &AppService) -> Color {
    let info = service.info();
    let (id, side, plain) = if info.theme == "light" {
        (info.theme_light, "light", LIGHT)
    } else {
        (info.theme_dark, "dark", DARK)
    };
    color_of(&id, side, |id| service.user_theme(id)).unwrap_or(plain)
}

/// `of_user` reads a theme of the user. Ours come first: the page never
/// shows a theme of the user with the name of one of them.
fn color_of(id: &str, side: &str, of_user: impl Fn(&str) -> Option<String>) -> Option<Color> {
    if ["dark", "light"].contains(&id) {
        return None;
    }
    let read = |text: &str| serde_json::from_str::<ThemeColors>(text).ok();
    let theme = FILES
        .iter()
        .filter_map(|text| read(text))
        .find(|theme| theme.id == id)
        .or_else(|| read(&of_user(id)?))?;
    (theme.base == side).then(|| theme.window())?
}

/// `#rgb` or `#rrggbb`, as the page.
fn hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = number.to_be_bytes();
    match digits.len() {
        6 => Some(Color(r, g, b, 0xFF)),
        3 => Some(Color((g & 15) * 17, (b >> 4) * 17, (b & 15) * 17, 0xFF)),
        _ => None,
    }
}

/// What is seen around the page while the window is resized.
pub fn color_window(window: &WebviewWindow, service: &AppService) {
    let _ = window.set_background_color(Some(window_color(service)));
}

// ---- The themes of the user ---------------------------------------------

#[tauri::command]
pub async fn user_themes(state: State<'_, AppState>) -> Answer<Vec<ThemeFile>> {
    let service = service(&state)?;
    blocking(move || Ok(service.user_themes())).await
}

/// "Import...": the files chosen in the system file picker, already read.
/// `None` when the user cancels.
#[tauri::command]
pub async fn pick_themes(
    title: String,
    kind: String,
    window: WebviewWindow,
) -> Answer<Option<Vec<PickedTheme>>> {
    let app = window.app_handle().clone();
    blocking(move || {
        let picked = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .add_filter(kind, &["json"])
            .blocking_pick_files();
        Ok(picked.map(|files| {
            let paths: Vec<PathBuf> = files
                .into_iter()
                .filter_map(|file| file.into_path().ok())
                .collect();
            read_picked_themes(&paths)
        }))
    })
    .await
}

/// "Export...": asks where, and writes the file. Its path, or `None` when
/// the user cancels.
#[tauri::command]
pub async fn export_theme(
    title: String,
    kind: String,
    name: String,
    text: String,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<Option<String>> {
    let service = service(&state)?;
    let app = window.app_handle().clone();
    blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .set_parent(&window)
            .set_title(title)
            .set_file_name(name)
            .add_filter(kind, &["json"])
            .blocking_save_file()
            .and_then(|file| file.into_path().ok())
        else {
            return Ok(None);
        };
        service
            .export_theme(&path, &text)
            .map_err(|error| error.view())?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

/// The editor and "Import...": the file is written at once.
#[tauri::command]
pub async fn save_user_theme(
    id: String,
    side: String,
    text: String,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<ThemesInUse> {
    let service = service(&state)?;
    let answer = service
        .save_user_theme(&id, &side, &text)
        .map_err(|error| error.view())?;
    color_window(&window, &service);
    Ok(answer)
}

#[tauri::command]
pub async fn delete_user_theme(
    id: String,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Answer<ThemesInUse> {
    let service = service(&state)?;
    let answer = service
        .delete_user_theme(&id)
        .map_err(|error| error.view())?;
    color_window(&window, &service);
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_is_black_from_the_first_moment() {
        let black = Some(Color(0, 0, 0, 0xFF));
        assert_eq!(color_of("oled", "dark", |_| None), black);
    }

    #[test]
    fn an_unknown_theme_or_the_wrong_side_is_the_plain_one() {
        assert_eq!(color_of("gone", "dark", |_| None), None);
        assert_eq!(color_of("oled", "light", |_| None), None);
    }

    #[test]
    fn a_theme_of_the_user_has_its_color_too() {
        let file = |colors: &str| {
            format!(r#"{{"format":1,"id":"x","name":"X","base":"light","colors":{colors}}}"#)
        };
        let color = |colors: &str| color_of("x", "light", |_| Some(file(colors)));
        assert_eq!(
            color(r##"{"window":"#102030"}"##),
            Some(Color(16, 32, 48, 0xFF))
        );
        assert_eq!(
            color(r##"{"text":7,"window":"#fa0"}"##),
            Some(Color(255, 170, 0, 0xFF))
        );
        // The page does not use these either.
        for wrong in [
            r#"{"window":"red"}"#,
            r#"{"window":7}"#,
            "{}",
            "[]",
            "nonsense",
        ] {
            assert_eq!(color(wrong), None, "{wrong}");
        }
        // A detail is over the main color.
        let detail = r##"{"window":"#111111"},"details":{"widget-bg":"#222222"}"##;
        assert_eq!(color(detail), Some(Color(34, 34, 34, 0xFF)));
    }

    #[test]
    fn a_theme_of_the_user_never_takes_the_place_of_ours() {
        let file = r##"{"id":"x","base":"light","colors":{"window":"#ff0000"}}"##;
        for ours in ["dark", "light", "oled"] {
            assert_eq!(color_of(ours, "light", |_| Some(file.to_owned())), None);
        }
    }

    #[test]
    fn only_whole_hex_colors_are_read() {
        assert_eq!(hex("#0a0B0c"), Some(Color(10, 11, 12, 0xFF)));
        assert_eq!(hex("#1aF"), Some(Color(0x11, 0xAA, 0xFF, 0xFF)));
        for text in [
            "", "#", "#0000", "000000", "#00000g", "#0000001", "#+00000", "#+00", "red",
        ] {
            assert_eq!(hex(text), None, "{text}");
        }
    }
}
