//! Launchers dropped on the window: is the file a launcher (Playnite and
//! Heroic are read, others are only named), and the games of the ones that
//! are read. Port of `launcher_utils/launcher_manager.py`.

use serde_json::Value;

use crate::py::{Environ, Os, text};
use crate::{fsx, heroic, playnite};

/// A game found in a launcher's library.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherGame {
    /// The launcher's own id (text for Playnite, as found in the file for
    /// Heroic).
    pub id: Value,
    pub name: String,
    /// The install folder; 3.x searched the saves from here.
    pub path: String,
    /// Heroic only: `sideload`, `legendary`, `gog` or `nile`.
    pub runner: Option<String>,
}

/// Launchers whose library is read.
const KNOWN_LAUNCHERS: &[&str] = &["playnite", "heroic"];

/// Launchers recognized but not read.
const UNKNOWN_LAUNCHERS: &[&str] = &[
    "gog galaxy",
    "goggalaxy",
    "epic games",
    "epicgameslauncher",
    "ubisoft connect",
    "upc",
    "uplay",
    "ea app",
    "eadesktop",
    "origin",
    "amazon games",
    "amazongames",
    "rockstar games",
    "rockstargameslauncher",
    "battle.net",
    "battlenet",
    "lutris",
    "itch",
    "itchio",
    "indiegala",
    "prime gaming",
];

/// The answer of `is_known_launcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherStatus {
    /// `playnite` or `heroic`.
    Supported(&'static str),
    /// One of the launchers only named.
    Unsupported(&'static str),
    NotFound,
}

/// `is_known_launcher` on an already resolved path (for a shortcut, its
/// target). A launcher matches when its name is the file name, or starts
/// it as a whole word (`Battle.net Launcher.exe`, `heroic-2.exe`), with or
/// without spaces, or is the name of a folder in the path.
///
/// 3.x also took any file name that merely *contained* the name of a
/// launcher it does not read, so games were refused as launchers:
/// "witcher3.exe" contains "itch", "ACOrigins.exe" contains "origin"
/// (test `differs_from_3x_game_named_like_a_launcher_is_a_game`).
pub fn known_launcher(target: &str, os: Os) -> LauncherStatus {
    let target_lower = text::lower(target);
    let file_name = os.basename(&target_lower);
    let stem = os.splitext(file_name).0;
    let matches_name = |name: &str| {
        stem == name
            || stem.starts_with(&format!("{name}-"))
            || stem.starts_with(&format!("{name}_"))
            || stem.starts_with(&format!("{name}."))
            || target_lower.contains(&format!("\\{name}\\"))
            || target_lower.contains(&format!("/{name}/"))
    };
    for &launcher in KNOWN_LAUNCHERS {
        let special = match launcher {
            "playnite" => {
                stem.contains("playnite.desktopapp") || stem.contains("playnite.fullscreenapp")
            }
            _ => {
                stem.contains("heroicgameslauncher")
                    || target_lower.contains("heroic games launcher")
                    || target_lower.contains("heroic-games-launcher")
            }
        };
        if matches_name(launcher) || special {
            return LauncherStatus::Supported(launcher);
        }
    }
    let stem_no_spaces = stem.replace(' ', "");
    let starts_word = |text: &str, name: &str| {
        text.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-', '_', '.']))
    };
    for &launcher in UNKNOWN_LAUNCHERS {
        // Folders are matched without spaces only: games live in folders
        // named after their store ("Epic Games\Fortnite").
        let normalized = launcher.replace(' ', "");
        if matches_name(&normalized)
            || starts_word(stem, launcher)
            || starts_word(&stem_no_spaces, &normalized)
        {
            return LauncherStatus::Unsupported(launcher);
        }
    }
    LauncherStatus::NotFound
}

/// What `launcher_manager.detect_and_find_profiles` found.
#[derive(Debug, Clone, PartialEq)]
pub struct LauncherLibrary {
    /// Display name: `Playnite` or `Heroic Games Launcher`.
    pub launcher: &'static str,
    /// Games; empty when the library could not be read (3.x then said "No
    /// games were found").
    pub games: Vec<LauncherGame>,
}

/// Why the launcher library cannot be shown.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LauncherError {
    /// Playnite is running and holds its database.
    #[error("the Playnite database is locked (is Playnite running?): {db_path}")]
    PlayniteLocked { db_path: String },
}

/// `launcher_manager.detect_and_find_profiles(target)`: `None` when the
/// path names no readable launcher.
///
/// # Errors
/// [`LauncherError::PlayniteLocked`].
pub fn detect_and_find_profiles(
    target: &str,
    os: Os,
    environ: &Environ,
) -> Result<Option<LauncherLibrary>, LauncherError> {
    if target.is_empty() {
        return Ok(None);
    }
    let lower = text::lower(target);
    let path_to_scan = if fsx::isfile(target) {
        os.dirname(target)
    } else {
        target.to_owned()
    };
    if lower.contains("playnite") {
        let games = match playnite::find_profiles(Some(&path_to_scan), os, environ) {
            Ok(games) => games,
            Err(playnite::PlayniteError::Locked { db_path }) => {
                return Err(LauncherError::PlayniteLocked { db_path });
            }
        };
        return Ok(Some(LauncherLibrary {
            launcher: "Playnite",
            games,
        }));
    }
    if lower.contains("heroic") {
        return Ok(Some(LauncherLibrary {
            launcher: "Heroic Games Launcher",
            games: heroic::find_profiles(os, environ),
        }));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_names() {
        let os = Os::Windows;
        assert_eq!(
            known_launcher(r"C:\Playnite\Playnite.DesktopApp.exe", os),
            LauncherStatus::Supported("playnite")
        );
        assert_eq!(
            known_launcher(r"C:\Apps\heroic.exe", os),
            LauncherStatus::Supported("heroic")
        );
        assert_eq!(
            known_launcher(r"C:\Apps\Heroic Games Launcher\x.exe", os),
            LauncherStatus::Supported("heroic")
        );
        assert_eq!(
            known_launcher(r"C:\Apps\upc.exe", os),
            LauncherStatus::Unsupported("upc")
        );
        assert_eq!(
            known_launcher(r"C:\GOG Galaxy\GalaxyClient.exe", os),
            LauncherStatus::NotFound
        );
        assert_eq!(
            known_launcher(r"C:\Games\Hollow Knight\hollow_knight.exe", os),
            LauncherStatus::NotFound
        );
    }

    #[test]
    fn launchers_that_are_not_read() {
        let os = Os::Windows;
        for (path, launcher) in [
            (r"C:\Battle.net\Battle.net Launcher.exe", "battle.net"),
            (r"C:\Amazon\Amazon Games UI.exe", "amazon games"),
            (r"C:\Ubisoft\UbisoftConnect.exe", "ubisoft connect"),
            (r"C:\Epic\EpicGamesLauncher.exe", "epicgameslauncher"),
            (r"C:\Apps\itch-setup.exe", "itch"),
            (r"C:\Apps\lutris\run.exe", "lutris"),
        ] {
            assert_eq!(
                known_launcher(path, os),
                LauncherStatus::Unsupported(launcher),
                "{path}"
            );
        }
        // A game in the store's default folder is still a game.
        assert_eq!(
            known_launcher(r"C:\Program Files\Epic Games\Fortnite\Fortnite.exe", os),
            LauncherStatus::NotFound
        );
    }

    #[test]
    fn differs_from_3x_game_named_like_a_launcher_is_a_game() {
        let os = Os::Windows;
        assert_eq!(
            known_launcher(r"C:\Games\The Witcher 3\bin\x64\witcher3.exe", os),
            LauncherStatus::NotFound
        );
        assert_eq!(
            known_launcher(r"C:\Games\ACO\ACOrigins.exe", os),
            LauncherStatus::NotFound
        );
    }
}
