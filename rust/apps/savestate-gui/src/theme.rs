//! The color of the window before the page is drawn. The page knows the
//! themes and draws them (`ui/src/common/theme.ts`); here only the color of
//! the window is read, from the same files, so nothing flashes at the start.

use serde::Deserialize;
use ss_service::AppInfo;
use tauri::window::Color;

/// `--window-bg` of Dark and Light (`ui/src/common/themes.css`).
pub const DARK: Color = Color(0x1E, 0x1E, 0x1E, 0xFF);
const LIGHT: Color = Color(0xEC, 0xED, 0xF0, 0xFF);

/// The themes made of a file, the same ones the page has.
const FILES: [&str; 1] = [include_str!("../ui/src/themes/oled.json")];

#[derive(Deserialize)]
struct ThemeFile {
    id: String,
    base: String,
    colors: Colors,
}

#[derive(Deserialize)]
struct Colors {
    window: Option<String>,
}

/// The theme in use, or the plain one of its side when it is not known.
pub fn window_color(info: &AppInfo) -> Color {
    if info.theme == "light" {
        color_of(&info.theme_light, "light").unwrap_or(LIGHT)
    } else {
        color_of(&info.theme_dark, "dark").unwrap_or(DARK)
    }
}

fn color_of(id: &str, side: &str) -> Option<Color> {
    let file = FILES
        .iter()
        .filter_map(|text| serde_json::from_str::<ThemeFile>(text).ok())
        .find(|theme| theme.id == id && theme.base == side)?;
    hex(&file.colors.window?)
}

/// `#rrggbb`.
fn hex(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#').filter(|digits| {
        digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    })?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    let [_, r, g, b] = number.to_be_bytes();
    Some(Color(r, g, b, 0xFF))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oled_is_black_from_the_first_moment() {
        assert_eq!(color_of("oled", "dark"), Some(Color(0, 0, 0, 0xFF)));
    }

    #[test]
    fn an_unknown_theme_or_the_wrong_side_is_the_plain_one() {
        assert_eq!(color_of("gone", "dark"), None);
        assert_eq!(color_of("oled", "light"), None);
    }

    #[test]
    fn only_whole_hex_colors_are_read() {
        assert_eq!(hex("#0a0B0c"), Some(Color(10, 11, 12, 0xFF)));
        for text in [
            "", "#", "#000", "000000", "#00000g", "#0000001", "#+00000", "red",
        ] {
            assert_eq!(hex(text), None, "{text}");
        }
    }
}
