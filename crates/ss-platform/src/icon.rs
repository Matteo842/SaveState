//! The icon of the backup shortcuts (3.x `ensure_persistent_icon`).
//!
//! 3.x pointed the shortcut at `icons/SaveStateIconBK.ico` next to the
//! program. 4.0:
//!
//! - Windows: the icon inside `SaveState.exe` itself (`<exe>,0`, the 3.x
//!   fallback), so there is no loose file that can go missing.
//! - Linux: a `.desktop` file needs an image file. Inside an `AppImage` the
//!   program's own files are in a temporary mount that is gone after
//!   SaveState closes (the 3.x icon broke there), so the PNG is copied
//!   once to `~/.local/share/icons/hicolor/256x256/apps/`, the place the
//!   freedesktop icon theme specification gives for per-user icons.

use std::io;
use std::path::{Path, PathBuf};

use crate::shortcut::ShortcutIcon;

/// The icon file name: the application id (`identifier` in
/// `tauri.conf.json`).
pub const ICON_FILE_NAME: &str = "io.github.matteo842.savestate.png";

/// The 256 x 256 application icon. On Windows only for the picture of a
/// backup shortcut without a game icon: the rest uses the icon inside the
/// program.
pub const APP_ICON_PNG: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../apps/savestate-gui/icons/icon.png"
));

/// Where the per-user copy goes: `<data home>/icons/hicolor/256x256/apps/`.
pub fn icon_path(data_home: &Path) -> PathBuf {
    data_home
        .join("icons")
        .join("hicolor")
        .join("256x256")
        .join("apps")
        .join(ICON_FILE_NAME)
}

/// Writes `png` to [`icon_path`] when it is missing or different, and
/// returns the path.
///
/// # Errors
/// The folder or the file cannot be written.
pub fn ensure_icon(data_home: &Path, png: &[u8]) -> io::Result<PathBuf> {
    let path = icon_path(data_home);
    if std::fs::read(&path).is_ok_and(|old| old == png) {
        return Ok(path);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::fsx::write_replace(&path, png)?;
    Ok(path)
}

/// `$XDG_DATA_HOME`, else `~/.local/share`.
pub fn data_home(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    var("XDG_DATA_HOME")
        .map(PathBuf::from)
        // A relative value is invalid (XDG Base Directory specification).
        .filter(|dir| dir.has_root())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".local").join("share")))
}

/// The icon for a new shortcut on this system: on Windows the program's
/// own; on Linux the per-user PNG, or the theme icon `document-save` (the
/// 3.x fallback) when it cannot be written.
pub fn shortcut_icon() -> ShortcutIcon {
    #[cfg(windows)]
    {
        ShortcutIcon::Program
    }
    #[cfg(not(windows))]
    {
        data_home(&|name| std::env::var_os(name))
            .and_then(|home| ensure_icon(&home, APP_ICON_PNG).ok())
            .map_or_else(
                || ShortcutIcon::Theme("document-save".to_owned()),
                ShortcutIcon::File,
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_is_written_once() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = ensure_icon(dir.path(), b"png-1").expect("write");
        assert!(path.ends_with("icons/hicolor/256x256/apps/io.github.matteo842.savestate.png"));
        let modified = std::fs::metadata(&path)
            .expect("meta")
            .modified()
            .expect("time");
        ensure_icon(dir.path(), b"png-1").expect("same");
        assert_eq!(
            std::fs::metadata(&path)
                .expect("meta")
                .modified()
                .expect("time"),
            modified
        );
        ensure_icon(dir.path(), b"png-2").expect("changed");
        assert_eq!(std::fs::read(&path).expect("read"), b"png-2");
    }

    #[test]
    fn data_home_from_xdg_or_home() {
        let xdg = |name: &str| match name {
            "XDG_DATA_HOME" => Some("/data/me".into()),
            "HOME" => Some("/home/me".into()),
            _ => None,
        };
        assert_eq!(data_home(&xdg), Some(PathBuf::from("/data/me")));
        let home = |name: &str| (name == "HOME").then(|| "/home/me".into());
        assert_eq!(
            data_home(&home),
            Some(Path::new("/home/me").join(".local").join("share"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn embedded_icon_is_a_png() {
        assert!(APP_ICON_PNG.starts_with(b"\x89PNG"));
    }
}
