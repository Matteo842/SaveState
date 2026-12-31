//! Step 2 of a drop: where are the saves of the dropped game? The search is
//! `ss-detect` (a 1:1 port of 3.x `DetectionWorkerThread`). Here
//! the result is made ready for the 3.x dialogs: paths shortened as
//! `common/utils.py` `shorten_save_path` does, and the "saves inside" badge
//! of `save_path_selection_dialog.py`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use serde_json::Value;
use ss_detect::config::{COMMON_SAVE_EXTENSIONS, COMMON_SAVE_FILENAMES};
use ss_detect::ini_scan::{self, Control, Engine, Message, Outcome, PathEntry, Request, Status};
use ss_detect::{DetectEnv, Reads, SteamGame};
use ss_log::Work;
use ss_sources::py::{Environ, Os, text};
use ss_sources::steam::{InstalledSteamGames, installed_games_for};

use crate::drop::GameRequest;
use crate::error::ServiceError;
use crate::log_games;
use crate::service::AppService;

/// 3.x default `ini_whitelist` (`core/settings_manager.py`).
const INI_WHITELIST: &[&str] = &[
    "steam_emu.ini",
    "user_steam_emu.ini",
    "config.ini",
    "settings.ini",
    "user.ini",
    "codex.ini",
    "cream_api.ini",
    "goglog.ini",
    "CPY.ini",
    "ds.ini",
];

/// 3.x default `ini_blacklist`.
const INI_BLACKLIST: &[&str] = &[
    "reshade.ini",
    "reshade_presets.ini",
    "dxvk.conf",
    "d3d9.ini",
    "d3d11.ini",
    "opengl32.ini",
    "graphicsconfig.ini",
    "unins.ini",
    "unins000.ini",
    "browscap.ini",
];

/// 3.x `LINUX_SAVE_PATH_SHORTCUTS` (`common/utils.py`).
const LINUX_SHORTCUTS: &[(&str, &str)] = &[
    (
        "~/.var/app/com.valvesoftware.Steam/.local/share/Steam",
        "Flatpak Steam",
    ),
    (
        "~/.var/app/com.valvesoftware.Steam/data/Steam",
        "Flatpak Steam",
    ),
    ("~/snap/steam/common/.local/share/Steam", "Snap Steam"),
    ("~/.steam/debian-installation", "Steam"),
    ("~/.local/share/Steam", "Steam"),
    ("~/.steam/steam", "Steam"),
    ("~/.steam/root", "Steam"),
    ("~/.godot/app_userdata", "Godot"),
    ("~/.local/share", "XDG data"),
    ("~/.config", "XDG config"),
    ("~/.var/app", "Flatpak"),
    ("~/.wine", "Wine prefix"),
    ("~/.renpy", "Ren'Py"),
    ("~/snap", "Snap"),
];

/// One folder the search found, ready for the path choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundPath {
    pub path: String,
    /// The shown text: `prefix` in bold, then `rest` (3.x
    /// `BoldPrefixDelegate`). Without shortening `prefix` is empty.
    pub prefix: String,
    pub rest: String,
    pub score: i64,
    /// `true` "saves inside", `false` "no saves detected", `None` "unknown".
    pub has_saves: Option<bool>,
}

/// The answer of the save-folder search (3.x `on_detection_finished`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Detection {
    /// Folders found, best score first.
    Found { paths: Vec<FoundPath> },
    /// Nothing found: the user enters the folder.
    NotFound,
    /// Stopped with Cancel ("Search interrupted.").
    Interrupted,
    /// "Error during heuristic search: {0}" with `message`; `None` is the
    /// 3.x "Internal error during result handling.".
    Error { message: Option<String> },
}

impl AppService {
    /// Step 2: the save-folder search for a dropped game. Reads the disk for
    /// seconds and never writes; one at a time with backups and restores,
    /// and [`AppService::cancel`] stops it.
    ///
    /// # Errors
    /// [`ServiceError::Busy`].
    pub fn detect_save_paths(
        &self,
        game: &GameRequest,
        steam_path: Option<&str>,
    ) -> Result<Detection, ServiceError> {
        let _job = self.start_job()?;
        let name = &game.profile_name;
        let work = Work::start(format!("search of the saves of '{name}'"));
        log_games::search_started(
            name,
            game.install_dir.as_deref(),
            game.steam_app_id.as_deref(),
        );
        // 3.x passed the Steam game list only for Steam links.
        let steam_games = if game.with_steam_games {
            installed_games_for(steam_path)
        } else {
            InstalledSteamGames::default()
        };
        let search = Search::new(self, steam_path, &steam_games);
        search.log_places();
        let detection = search.game(game, self.cancel_flag());
        log_games::search_ended(name, &detection, &work);
        Ok(detection)
    }
}

/// The save-folder search with everything it needs to know, so several
/// games can be searched without reading the settings, the Steam game list
/// and the same folders again. What it read from the disk goes away with it:
/// the next search looks again.
pub(crate) struct Search {
    env: DetectEnv,
    steam_games: Vec<SteamGame>,
    ini_whitelist: Vec<String>,
    ini_blacklist: Vec<String>,
    /// Show the paths shortened (setting `shorten_paths_enabled`).
    shorten: bool,
    reads: Arc<Reads>,
}

/// An installed Steam game and the Steam account whose saves are searched.
pub(crate) struct SteamSearch<'a> {
    pub name: &'a str,
    pub app_id: &'a str,
    pub install_dir: &'a str,
    /// The `userdata` folder of Steam, and the account's folder in it.
    pub userdata: Option<&'a str>,
    pub account: Option<&'a str>,
}

impl Search {
    pub(crate) fn new(
        service: &AppService,
        steam_path: Option<&str>,
        steam_games: &InstalledSteamGames,
    ) -> Self {
        let settings = service.context().settings;
        let list = |key: &str, default: &[&str]| -> Vec<String> {
            // 3.x: a value that is not a list gives the default list.
            match settings.extra.get(key) {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect(),
                _ => default.iter().map(|name| (*name).to_string()).collect(),
            }
        };
        Self {
            env: DetectEnv {
                environ: service.environ(),
                steam_install_path: steam_path.map(str::to_string),
            },
            steam_games: steam_games
                .games
                .iter()
                .map(|game| SteamGame {
                    appid: game.app_id.clone(),
                    name: game.name.clone(),
                })
                .collect(),
            ini_whitelist: list("ini_whitelist", INI_WHITELIST),
            ini_blacklist: list("ini_blacklist", INI_BLACKLIST),
            shorten: settings
                .extra
                .get("shorten_paths_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            reads: Arc::default(),
        }
    }

    /// The places looked in go to the log.
    pub(crate) fn log_places(&self) {
        log_games::looks_in(&self.env.environ, self.env.steam_install_path.as_deref());
    }

    /// 3.x `DetectionWorkerThread`: the INI files of the game, then the
    /// search by name.
    pub(crate) fn game(&self, game: &GameRequest, cancel: &AtomicBool) -> Detection {
        let _sharing = self.reads.share();
        let request = Request {
            game_install_dir: game.install_dir.clone(),
            profile_name_suggestion: game.profile_name.clone(),
            ini_whitelist: self.ini_whitelist.clone(),
            ini_blacklist: self.ini_blacklist.clone(),
            installed_steam_games: if game.with_steam_games {
                self.steam_games.clone()
            } else {
                Vec::new()
            },
            steam_app_id: game.steam_app_id.clone(),
        };
        let engine = if cfg!(windows) {
            Engine::Windows
        } else {
            Engine::Linux
        };
        let is_running = || !cancel.load(Ordering::Relaxed);
        let outcome = ini_scan::detect(
            &request,
            &self.env,
            engine,
            Control {
                cancellation_requested: false,
                is_running: &is_running,
                // The search by name stops too, not only the INI files.
                manager: Some(cancel),
            },
            &mut |_progress| {},
        );
        if cancel.load(Ordering::Relaxed) {
            return Detection::Interrupted;
        }
        match outcome {
            Outcome::NotStarted
            | Outcome::Finished {
                message: Some(Message::Interrupted),
                ..
            } => Detection::Interrupted,
            Outcome::Finished {
                message: Some(Message::HeuristicError(text)),
                ..
            } => Detection::Error {
                message: Some(text),
            },
            Outcome::Finished {
                status: Status::Found,
                path_data,
                ..
            } => self.found(&path_data, game.install_dir.as_deref()),
            Outcome::Finished {
                status: Status::NotFound,
                ..
            } => Detection::NotFound,
            Outcome::Finished { .. } => Detection::Error { message: None },
        }
    }

    /// 3.x `SteamSearchWorkerThread`: a game of the Steam window. Only the
    /// search by name, which also gets the `userdata` folder and the
    /// account. A failed search is an error the window shows; 3.x said "no
    /// path found".
    pub(crate) fn steam_game(&self, game: &SteamSearch<'_>, cancel: &AtomicBool) -> Detection {
        // Both searches take the same request.
        #[cfg(not(windows))]
        use ss_detect::linux::{Request as NameRequest, guess_save_path};
        #[cfg(windows)]
        use ss_detect::windows::{Request as NameRequest, guess_save_path};

        let _sharing = self.reads.share();
        let request = NameRequest {
            game_name: game.name.to_string(),
            game_install_dir: Some(game.install_dir.to_string()),
            appid: Some(game.app_id.to_string()),
            steam_userdata_path: game.userdata.map(str::to_string),
            steam_id3_to_use: game.account.map(str::to_string),
            is_steam_game: true,
            installed_steam_games: Some(self.steam_games.clone()),
        };
        let found = guess_save_path(&request, &self.env, Some(cancel));
        if cancel.load(Ordering::Relaxed) {
            return Detection::Interrupted;
        }
        match found {
            Err(error) => Detection::Error {
                message: Some(error.to_string()),
            },
            Ok(found) if found.is_empty() => Detection::NotFound,
            Ok(found) => self.found(
                &found
                    .into_iter()
                    .map(|candidate| PathEntry {
                        path: candidate.path,
                        score: candidate.score,
                        has_saves: Some(candidate.has_saves),
                    })
                    .collect::<Vec<_>>(),
                Some(game.install_dir),
            ),
        }
    }

    /// A save folder known without a search (the list of save folders).
    pub(crate) fn known(&self, path: &str, install_dir: Option<&str>) -> FoundPath {
        let entry = PathEntry {
            path: path.to_owned(),
            score: 0,
            has_saves: Some(true),
        };
        found_path(&entry, self.shorten, install_dir, &self.env.environ)
    }

    fn found(&self, entries: &[PathEntry], install_dir: Option<&str>) -> Detection {
        Detection::Found {
            paths: entries
                .iter()
                .map(|entry| found_path(entry, self.shorten, install_dir, &self.env.environ))
                .collect(),
        }
    }
}

fn found_path(
    entry: &PathEntry,
    shorten: bool,
    install_dir: Option<&str>,
    environ: &Environ,
) -> FoundPath {
    // 3.x normalizes each path for the dialog (`os.path.normpath`).
    let path = Os::HOST.normpath(&entry.path);
    let (prefix, rest) = if shorten {
        shorten_save_path(&path, install_dir, Os::HOST, environ)
    } else {
        (String::new(), path.clone())
    };
    // A folder from an INI file has no flag: the quick look decides
    // between "saves inside" and "unknown".
    let has_saves = entry
        .has_saves
        .or_else(|| quick_check_contains_saves(&path).then_some(true));
    FoundPath {
        path,
        prefix,
        rest,
        score: entry.score,
        has_saves,
    }
}

/// `_quick_check_contains_saves`: a file at the top of the folder with a
/// common save extension, or a common save word in its name.
fn quick_check_contains_saves(path: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|entry| {
        if !entry.path().is_file() {
            return false;
        }
        let lower = text::lower(&entry.file_name().to_string_lossy());
        let ext = Os::HOST.splitext(&lower).1.to_string();
        COMMON_SAVE_EXTENSIONS.contains(&ext.as_str())
            || COMMON_SAVE_FILENAMES.iter().any(|key| lower.contains(key))
    })
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// Splits `text` after `chars` characters.
fn split_chars(text: &str, chars: usize) -> (String, String) {
    let at = text
        .char_indices()
        .nth(chars)
        .map_or(text.len(), |(at, _)| at);
    (text[..at].to_string(), text[at..].to_string())
}

/// 3.x `shorten_save_path`: `(bold prefix, rest)`. The game's folder
/// becomes "game folder", `C:\Users\<name>\` is dropped (the next folder is
/// bold), on Linux the known places get a short name or `~`.
fn shorten_save_path(
    path: &str,
    install_dir: Option<&str>,
    os: Os,
    environ: &Environ,
) -> (String, String) {
    if path.is_empty() {
        return (String::new(), String::new());
    }
    let original = path;
    let sep = os.sep();
    let mut path = os.normpath(path);
    let mut prefix_len = 0;
    let windows = os == Os::Windows;

    if let Some(dir) = install_dir.filter(|dir| !dir.is_empty()) {
        let norm_dir = os.normpath(dir);
        let (compare_dir, compare_path) = if windows {
            (text::lower(&norm_dir), text::lower(&path))
        } else {
            (norm_dir.clone(), path.clone())
        };
        let install_prefix = format!("{}{sep}", compare_dir.trim_end_matches(sep));
        if compare_path == compare_dir || compare_path.starts_with(&install_prefix) {
            let (_, remaining) = split_chars(&path, char_len(&norm_dir));
            let remaining = remaining.trim_start_matches(sep);
            if !remaining.is_empty() {
                return ("game folder".to_string(), format!("{sep}{remaining}"));
            }
        }
    }

    if windows {
        if let Some(matched) = users_prefix_len(&path) {
            path = path[matched..].to_string();
            prefix_len = match path.find('\\') {
                Some(first) if first > 0 => char_len(&path[..first]),
                _ => char_len(&path),
            };
        }
    } else {
        let home = os.normpath(&os.expanduser("~", environ));
        let mut shortcuts = Vec::new();
        for (key, alias) in [
            ("XDG_DATA_HOME", "XDG data"),
            ("XDG_CONFIG_HOME", "XDG config"),
        ] {
            if let Some(value) = environ.get_non_empty(key) {
                shortcuts.push((os.normpath(value), alias));
            }
        }
        for (shortcut, alias) in LINUX_SHORTCUTS {
            let expanded = match shortcut.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
                _ => (*shortcut).to_string(),
            };
            shortcuts.push((os.normpath(&expanded), *alias));
        }
        // Longest roots win (stable, as Python `sorted(reverse=True)`).
        shortcuts.sort_by_key(|(root, _)| std::cmp::Reverse(char_len(root)));
        let matched = shortcuts.iter().find_map(|(root, alias)| {
            let root_prefix = format!("{}/", root.trim_end_matches('/'));
            (path == *root || path.starts_with(&root_prefix)).then(|| {
                let (_, remaining) = split_chars(&path, char_len(root));
                let remaining = remaining.trim_start_matches('/').to_string();
                (*alias, remaining)
            })
        });
        if let Some((alias, remaining)) = matched {
            path = if remaining.is_empty() {
                alias.to_string()
            } else {
                format!("{alias}/{remaining}")
            };
            prefix_len = char_len(alias);
        } else {
            let home_prefix = format!("{}/", home.trim_end_matches('/'));
            if path == home || path.starts_with(&home_prefix) {
                let (_, after) = split_chars(&path, char_len(&home));
                path = format!("~{after}");
                prefix_len = 1;
            }
        }
    }

    // Shortened too much: the original path.
    if char_len(&path) < 10 && char_len(original) > 20 {
        return (String::new(), original.to_string());
    }
    split_chars(&path, prefix_len)
}

/// Length in bytes of `^[A-Za-z]:\\Users\\[^\\]+\\` (case-insensitive).
fn users_prefix_len(path: &str) -> Option<usize> {
    let bytes = path.as_bytes();
    let head = b"\\users\\";
    if bytes.len() < 2 + head.len()
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !bytes[2..2 + head.len()].eq_ignore_ascii_case(head)
    {
        return None;
    }
    let name_start = 2 + head.len();
    let name_len = path[name_start..].find('\\')?;
    (name_len > 0).then_some(name_start + name_len + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(path: &str, install: Option<&str>) -> (String, String) {
        shorten_save_path(path, install, Os::Windows, &Environ::default())
    }

    #[test]
    fn windows_examples_of_3x() {
        assert_eq!(
            win(
                r"E:\Lies Of P (2023)\Lies of P\LiesofP\Saved\SaveGames",
                Some(r"E:\Lies Of P (2023)\Lies of P")
            ),
            ("game folder".into(), r"\LiesofP\Saved\SaveGames".into())
        );
        assert_eq!(
            win(
                r"C:\Users\Matteo842\Documents\Dolphin Emulator\GC\EUR\Card A",
                None
            ),
            (
                "Documents".into(),
                r"\Dolphin Emulator\GC\EUR\Card A".into()
            )
        );
        // Not under Users: normalized, nothing bold.
        assert_eq!(
            win("D:/Games/Saves", None),
            (String::new(), r"D:\Games\Saves".into())
        );
        // Too short after shortening: the original.
        assert_eq!(
            win(r"C:\Users\SomeLongUserName\Saves", None),
            (String::new(), r"C:\Users\SomeLongUserName\Saves".into())
        );
    }

    #[test]
    fn linux_examples_of_3x() {
        let environ = Environ::from_pairs([("HOME", "/home/username")]);
        let linux = |path: &str| shorten_save_path(path, None, Os::Linux, &environ);
        assert_eq!(
            linux("/home/username/.local/share/Steam/userdata/123/456/remote"),
            ("Steam".into(), "/userdata/123/456/remote".into())
        );
        assert_eq!(
            linux("/home/username/.var/app/com.example.Game/data/saves"),
            ("Flatpak".into(), "/com.example.Game/data/saves".into())
        );
        assert_eq!(
            linux("/home/username/Games/MyGame/saves"),
            ("~".into(), "/Games/MyGame/saves".into())
        );
    }

    #[test]
    fn quick_check_finds_save_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().display().to_string();
        assert!(!quick_check_contains_saves(&folder));
        std::fs::write(dir.path().join("readme.txt"), "x").expect("write");
        assert!(!quick_check_contains_saves(&folder));
        std::fs::write(dir.path().join("SLOT1.SAV"), "x").expect("write");
        assert!(quick_check_contains_saves(&folder));
    }
}
