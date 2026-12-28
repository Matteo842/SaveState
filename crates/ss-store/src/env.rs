//! What [`ConfigLocation::resolve`](crate::ConfigLocation::resolve) needs to
//! know about the computer, gathered in one value. The programs read it from
//! the system with [`Env::from_system`]; tests build it by hand inside a
//! temporary folder, so they never see the real `AppData`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Name of the per-user folder of SaveState (same as 3.x).
pub const APP_DIR_NAME: &str = "SaveState";

/// Name of the backup folder that 3.x proposes by default.
pub const DEFAULT_BACKUP_DIR_NAME: &str = "GameSaveBackups";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// `--config-dir` given on the command line.
    pub config_dir_arg: Option<PathBuf>,
    /// Folder of the running program. In a Flatpak nothing can be written
    /// there: the private data folder of the Flatpak (`XDG_DATA_HOME`), so
    /// portable mode has a place for its pointer file.
    pub exe_dir: Option<PathBuf>,
    /// Value of the `APPIMAGE` variable: on Linux, the path of the
    /// `.AppImage` file (the program itself runs from a read-only mount).
    pub appimage: Option<PathBuf>,
    /// Per-user data folder of SaveState: `%LOCALAPPDATA%\SaveState` on
    /// Windows, `$XDG_DATA_HOME/SaveState` (default
    /// `~/.local/share/SaveState`) on Linux.
    pub app_data_dir: Option<PathBuf>,
    /// Backup folder used when the settings name none (see [`default_backup_dir`]).
    pub default_backup_dir: PathBuf,
}

impl Env {
    /// Reads the real environment. Only the programs call this.
    pub fn from_system(config_dir_arg: Option<PathBuf>) -> Self {
        Self {
            config_dir_arg,
            exe_dir: if cfg!(target_os = "linux") && Path::new("/.flatpak-info").exists() {
                non_empty_var("XDG_DATA_HOME").map(PathBuf::from)
            } else {
                std::env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_path_buf))
            },
            appimage: non_empty_var("APPIMAGE").map(PathBuf::from),
            app_data_dir: system_app_data_dir(),
            default_backup_dir: default_backup_dir(),
        }
    }
}

fn non_empty_var(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

fn system_app_data_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        non_empty_var("LOCALAPPDATA").map(PathBuf::from)
    } else {
        non_empty_var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| non_empty_var("HOME").map(|home| Path::new(&home).join(".local/share")))
    };
    base.map(|base| base.join(APP_DIR_NAME))
}

/// Backup folder that 3.x proposes on this computer (`config.py`,
/// `get_default_backup_dir`).
pub fn default_backup_dir() -> PathBuf {
    if cfg!(windows) {
        windows_default_backup_dir(|letter| Path::new(&format!("{letter}:\\")).exists())
    } else {
        non_empty_var("HOME")
            .map_or_else(PathBuf::new, PathBuf::from)
            .join(DEFAULT_BACKUP_DIR_NAME)
    }
}

/// The 3.x rule on Windows: `D:` when it exists; otherwise, when more than one
/// drive between `C:` and `J:` exists, the first that is not `C:`; otherwise `C:`.
pub fn windows_default_backup_dir(drive_exists: impl Fn(char) -> bool) -> PathBuf {
    let drives: Vec<char> = "CDEFGHIJ"
        .chars()
        .filter(|&letter| drive_exists(letter))
        .collect();
    let letter = if drives.contains(&'D') {
        'D'
    } else if drives.len() > 1 {
        drives
            .iter()
            .copied()
            .find(|&letter| letter != 'C')
            .unwrap_or('C')
    } else {
        'C'
    };
    PathBuf::from(format!("{letter}:\\{DEFAULT_BACKUP_DIR_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_drives(letters: &'static str) -> PathBuf {
        windows_default_backup_dir(|letter| letters.contains(letter))
    }

    #[test]
    fn windows_default_backup_dir_follows_3x() {
        assert_eq!(with_drives("CDE"), PathBuf::from(r"D:\GameSaveBackups"));
        assert_eq!(with_drives("CEF"), PathBuf::from(r"E:\GameSaveBackups"));
        assert_eq!(with_drives("C"), PathBuf::from(r"C:\GameSaveBackups"));
        // Only one drive and it is not C: 3.x still answers C:.
        assert_eq!(with_drives("E"), PathBuf::from(r"C:\GameSaveBackups"));
        assert_eq!(with_drives(""), PathBuf::from(r"C:\GameSaveBackups"));
    }
}
