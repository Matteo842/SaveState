//! Heroic Games Launcher: the installed games of its four stores
//! (sideloaded, Epic through Legendary, GOG, Amazon through Nile). Same
//! files, stores and order as 3.x (`launcher_utils/heroic_manager.py`).
//!
//! Where 3.x was fragile, 4.0 is tolerant (each case checked against 3.x by
//! the parity tests):
//! - one entry with a value of an unexpected type (a number as install
//!   folder, a list as title) is skipped alone; 3.x stopped and showed an
//!   empty library;
//! - a file that is not the expected shape (a list where an object is
//!   expected) gives no games from that file only;
//! - a file starting with a UTF-8 byte-order mark is read; 3.x skipped it.

use serde_json::Value;

use crate::fsx;
use crate::launchers::LauncherGame;
use crate::py::{Environ, Os};

/// Where Heroic keeps its files, and how it was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroicInstall {
    Windows,
    Standard,
    Snap,
    Flatpak,
    MacOs,
}

const FLATPAK_PARTS: [&str; 6] = [
    ".var",
    "app",
    "com.heroicgameslauncher.hgl",
    "config",
    "heroic",
    "",
];

/// `get_heroic_config_path`: the Heroic configuration folder and the kind
/// of installation, or `None` when there is none.
pub fn config_path(os: Os, environ: &Environ) -> Option<(String, HeroicInstall)> {
    let flatpak_path = |home: &str| os.join(home, &FLATPAK_PARTS[..5]);
    match os {
        Os::Windows => {
            let appdata = environ.get_non_empty("APPDATA")?;
            let path = os.join(appdata, &["heroic"]);
            fsx::isdir(&path).then_some((path, HeroicInstall::Windows))
        }
        Os::Linux => {
            let home = os.expanduser("~", environ);
            if environ.get_non_empty("SNAP").is_some() {
                let real_home = environ.get("SNAP_REAL_HOME").unwrap_or(&home);
                let path = os.join(real_home, &[".config", "heroic"]);
                if fsx::isdir(&path) {
                    return Some((path, HeroicInstall::Snap));
                }
            } else if environ.get_non_empty("FLATPAK_ID").is_some() {
                let path = flatpak_path(&home);
                if fsx::isdir(&path) {
                    return Some((path, HeroicInstall::Flatpak));
                }
            }
            let path = os.join(&home, &[".config", "heroic"]);
            if fsx::isdir(&path) {
                return Some((path, HeroicInstall::Standard));
            }
            let path = flatpak_path(&home);
            fsx::isdir(&path).then_some((path, HeroicInstall::Flatpak))
        }
        Os::MacOs => {
            let home = os.expanduser("~", environ);
            let path = os.join(&home, &["Library", "Application Support", "heroic"]);
            fsx::isdir(&path).then_some((path, HeroicInstall::MacOs))
        }
    }
}

/// Reads a JSON file: `None` when it is missing, unreadable or not valid
/// JSON. A leading UTF-8 byte-order mark is allowed.
pub fn read_json_file(path: &str) -> Option<Value> {
    if !fsx::isfile(path) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok()
}

/// One game as the store readers return it, before the final filter.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    id: String,
    path: String,
    runner: &'static str,
}

/// The first of `keys` whose value is a non-empty text.
fn text<'a>(info: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| info.get(key)?.as_str().filter(|text| !text.is_empty()))
}

fn flag(info: &Value, key: &str) -> bool {
    info.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// The games of a store file that lists them as an array under `key`.
fn listed<'a>(data: Option<&'a Value>, key: &str) -> &'a [Value] {
    data.and_then(|data| data.get(key)?.as_array())
        .map_or(&[], Vec::as_slice)
}

/// The games of a store file that maps app names to games.
fn mapped(data: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    data.and_then(Value::as_object).into_iter().flatten()
}

/// `read_sideload_library`: installed games with a title; the folder is
/// `folder_name`, else the folder of `install.executable`.
fn read_sideload(os: Os, heroic: &str) -> Vec<Entry> {
    let data = read_json_file(&os.join(heroic, &["sideload_apps", "library.json"]));
    listed(data.as_ref(), "games")
        .iter()
        .filter(|game| flag(game, "is_installed"))
        .filter_map(|game| {
            let title = text(game, &["title"])?;
            let path = text(game, &["folder_name"])
                .map(str::to_owned)
                .or_else(|| {
                    let executable = text(game.get("install")?, &["executable"])?;
                    Some(os.dirname(executable))
                })?;
            Some(Entry {
                name: title.to_owned(),
                id: text(game, &["app_name"]).unwrap_or(title).to_owned(),
                path,
                runner: "sideload",
            })
        })
        .collect()
}

/// `read_legendary_library`: Heroic's own Legendary file, plus the one of a
/// Snap Heroic and of a Legendary installed alone on Linux; an app name
/// found in an earlier file is not taken again. DLCs are skipped.
fn read_legendary(os: Os, heroic: &str, install: HeroicInstall, environ: &Environ) -> Vec<Entry> {
    let mut paths = Vec::new();
    if install == HeroicInstall::Snap {
        let xdg = environ
            .get("XDG_CONFIG_HOME")
            .map_or_else(|| os.expanduser("~/.config", environ), str::to_owned);
        paths.push(os.join(&xdg, &["legendary", "installed.json"]));
    }
    paths.push(os.join(heroic, &["legendaryConfig", "legendary", "installed.json"]));
    if os == Os::Linux {
        let home = os.expanduser("~", environ);
        paths.push(os.join(&home, &[".config", "legendary", "installed.json"]));
    }
    let mut games: Vec<Entry> = Vec::new();
    for path in paths {
        let data = read_json_file(&path);
        for (app_name, info) in mapped(data.as_ref()) {
            let Some(title) = text(info, &["title"]) else {
                continue;
            };
            if flag(info, "is_dlc") || games.iter().any(|game| game.id == *app_name) {
                continue;
            }
            games.push(Entry {
                name: title.to_owned(),
                id: app_name.clone(),
                path: text(info, &["install_path"]).unwrap_or_default().to_owned(),
                runner: "legendary",
            });
        }
    }
    games
}

/// `read_gog_library`: installed games with a title and a folder, DLCs
/// skipped, each app name once.
fn read_gog(os: Os, heroic: &str) -> Vec<Entry> {
    let data = read_json_file(&os.join(heroic, &["gog_store", "installed.json"]));
    let mut games: Vec<Entry> = Vec::new();
    for info in listed(data.as_ref(), "installed") {
        let (Some(title), Some(path)) = (
            text(info, &["title"]),
            text(info, &["install_path", "installPath"]),
        ) else {
            continue;
        };
        let id = text(info, &["appName", "app_name"]).unwrap_or(title);
        if flag(info, "is_dlc") || games.iter().any(|game| game.id == id) {
            continue;
        }
        games.push(Entry {
            name: title.to_owned(),
            id: id.to_owned(),
            path: path.to_owned(),
            runner: "gog",
        });
    }
    games
}

/// `read_nile_library`: installed Amazon games with a title and a folder.
fn read_nile(os: Os, heroic: &str) -> Vec<Entry> {
    let data = read_json_file(&os.join(heroic, &["nile_config", "nile", "installed.json"]));
    mapped(data.as_ref())
        .filter_map(|(app_name, info)| {
            Some(Entry {
                name: text(info, &["title"])?.to_owned(),
                id: app_name.clone(),
                path: text(info, &["install_path", "installPath"])?.to_owned(),
                runner: "nile",
            })
        })
        .collect()
}

/// `find_heroic_profiles`: the installed games of all stores whose folder
/// exists, without repeated names (case-insensitive), in store order:
/// sideloaded, Epic, GOG, Amazon.
pub fn find_profiles(os: Os, environ: &Environ) -> Vec<LauncherGame> {
    let Some((heroic, install)) = config_path(os, environ) else {
        return Vec::new();
    };
    let mut all = read_sideload(os, &heroic);
    all.extend(read_legendary(os, &heroic, install, environ));
    all.extend(read_gog(os, &heroic));
    all.extend(read_nile(os, &heroic));

    let mut profiles = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();
    for game in all {
        if !fsx::isdir(&game.path) {
            continue;
        }
        let key = game.name.trim().to_lowercase();
        if seen_names.contains(&key) {
            continue;
        }
        seen_names.push(key);
        profiles.push(LauncherGame {
            id: Value::String(game.id),
            name: game.name,
            path: game.path,
            runner: Some(game.runner.to_owned()),
        });
    }
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heroic_with(file: &[&str], json: &str) -> (tempfile::TempDir, Environ) {
        let dir = tempfile::tempdir().expect("temp dir");
        let game = dir.path().join("Game");
        std::fs::create_dir(&game).expect("mkdir");
        let heroic = dir.path().join("heroic");
        let path = file.iter().fold(heroic, |path, part| path.join(part));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        let game_text = game.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(&path, json.replace("GAME", &game_text)).expect("write");
        let appdata = dir.path().to_string_lossy().into_owned();
        let environ = Environ::from_pairs([("APPDATA", appdata.as_str())]);
        (dir, environ)
    }

    fn names(environ: &Environ) -> Vec<String> {
        find_profiles(Os::Windows, environ)
            .into_iter()
            .map(|game| game.name)
            .collect()
    }

    #[test]
    fn differs_from_3x_bad_entry_is_skipped_alone() {
        let (_dir, environ) = heroic_with(
            &["gog_store", "installed.json"],
            r#"{"installed": [{"title": ["x"], "install_path": "GAME"},
                {"title": "Good", "install_path": "GAME", "appName": 5},
                {"title": "Dlc", "install_path": "GAME", "is_dlc": true}]}"#,
        );
        if cfg!(windows) {
            assert_eq!(names(&environ), ["Good"]);
        }
    }

    #[test]
    fn differs_from_3x_byte_order_mark_is_read() {
        let (_dir, environ) = heroic_with(
            &["nile_config", "nile", "installed.json"],
            "\u{feff}{\"a\": {\"title\": \"Amazon\", \"installPath\": \"GAME\"}}",
        );
        if cfg!(windows) {
            assert_eq!(names(&environ), ["Amazon"]);
        }
    }
}
