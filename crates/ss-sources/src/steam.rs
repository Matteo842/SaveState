//! Steam: where it is installed, its library folders, the installed games
//! and the user folders. Port of `common/steam_utils.py`.
//!
//! 3.x kept the results in module-level caches; here every function reads
//! the disk when called and the caller decides what to keep.
//!
//! Where 3.x was wrong, 4.0 reads the Steam files the way Steam writes them
//! (each one checked against 3.x by the parity tests):
//! - a manifest with a bad value is skipped alone (3.x stopped reading the
//!   whole library at that point);
//! - `StateFlags` is a set of bits: a game counts as installed when its
//!   folder exists and the flags say installed (4), update needed (2) or
//!   update started (1024), together with any other bit. 3.x accepted only
//!   the exact values 2, 4, 6 and 1026, so a game being updated (1030) was
//!   missing;
//! - a registry value that is not text is skipped and the next one is
//!   tried (3.x gave up on that whole registry hive);
//! - library paths are used as written (3.x halved doubled backslashes,
//!   which broke network paths `\\server\share`).

use std::path::Path;

use crate::fsx;
use crate::py::{Environ, host, ntpath, posixpath, text};
use crate::vdf::{VdfValue, read_vdf_file};

/// `STEAM_ID64_BASE`: `SteamID64` = `SteamID3` + this.
pub const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// Installed Steam entries that are not playable games.
const NON_GAME_APP_IDS: &[&str] = &[
    "228980", "1070560", "1391110", "1628350", "1493710", "1420170", "1826330",
];

/// Programs sold on Steam that have no saves: not in "Find Games". The
/// command line still lists them, as 3.x did.
const PROGRAM_APP_IDS: &[&str] = &[
    "431960",  // Wallpaper Engine
    "250820",  // SteamVR
    "365670",  // Blender
    "404790",  // Godot Engine
    "431730",  // Aseprite
    "629520",  // Soundpad
    "993090",  // Lossless Scaling
    "1905180", // OBS Studio
];

/// A program, not a game.
pub(crate) fn is_program(app_id: &str) -> bool {
    PROGRAM_APP_IDS.contains(&app_id)
}

const NON_GAME_NAME_KEYWORDS: &[&str] = &[
    "redistributables",
    "dedicated server",
    "steam linux runtime",
    "proton experimental",
    "proton easyanticheat",
    "proton battleye",
];

/// `_is_blacklisted_steam_app`.
pub fn is_blacklisted_app(app_id: &str, name: &str) -> bool {
    if NON_GAME_APP_IDS.contains(&app_id) {
        return true;
    }
    let name = text::lower(name);
    (name.contains("steam") && name.contains("runtime"))
        || NON_GAME_NAME_KEYWORDS
            .iter()
            .any(|keyword| name.contains(keyword))
}

// ---------------------------------------------------------------------------
// Where Steam is installed
// ---------------------------------------------------------------------------

/// The `Software\Valve\Steam` key of one registry hive. A value is `None`
/// when it is missing or is not text. Reading the registry is the caller's
/// job (`ss-platform`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteamRegistryKey {
    pub steam_path: Option<String>,
    pub install_path: Option<String>,
}

/// `_find_steam_windows`: `SteamPath`, then `InstallPath`, first under
/// HKCU then under HKLM; the first one naming an existing folder wins
/// (Steam writes `SteamPath` with `/`, it is normalized). `None` for a
/// hive means the key does not exist there.
pub fn steam_path_windows(
    current_user: Option<&SteamRegistryKey>,
    local_machine: Option<&SteamRegistryKey>,
) -> Option<String> {
    [current_user, local_machine]
        .into_iter()
        .flatten()
        .flat_map(|key| [&key.steam_path, &key.install_path])
        .flatten()
        .filter(|path| !path.is_empty())
        .map(|path| ntpath::normpath(path))
        .find(|path| fsx::isdir(path))
}

/// `_find_steam_linux`: the usual places (native, `XDG_DATA_HOME`, the
/// `~/.steam` links, Flatpak, Snap) in this order; the first folder that
/// looks like Steam wins. Same folder reached twice is checked once.
pub fn steam_path_linux(environ: &Environ) -> Option<String> {
    let user = |path: &str| posixpath::expanduser(path, environ);
    let xdg_data_home = environ
        .get("XDG_DATA_HOME")
        .map_or_else(|| user("~/.local/share"), str::to_owned);
    let candidates = [
        user("~/.local/share/Steam"),
        posixpath::join(&xdg_data_home, &["Steam"]),
        user("~/.steam/steam"),
        user("~/.steam/root"),
        user("~/.steam/debian-installation"),
        user("~/.var/app/com.valvesoftware.Steam/.local/share/Steam"),
        user("~/.var/app/com.valvesoftware.Steam/data/Steam"),
        user("~/snap/steam/common/.local/share/Steam"),
    ];
    let mut seen = Vec::new();
    for candidate in candidates {
        let candidate = posixpath::normpath(&candidate);
        let key = fsx::realpath_key(&candidate);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if !fsx::isdir(&candidate) {
            continue;
        }
        let inside = |part: &[&str]| posixpath::join(&candidate, part);
        let has_steam_sh = fsx::exists(&inside(&["steam.sh"]));
        let has_steamapps = fsx::isdir(&inside(&["steamapps"]));
        let has_userdata = fsx::isdir(&inside(&["userdata"]));
        let has_config_vdf = fsx::exists(&inside(&["config", "config.vdf"]));
        let has_library_vdf = fsx::exists(&inside(&["steamapps", "libraryfolders.vdf"]));
        if (has_steamapps && has_userdata) || has_config_vdf || has_library_vdf || has_steam_sh {
            return Some(posixpath::normpath(&candidate));
        }
    }
    None
}

/// `_find_steam_macos`, kept for completeness: 4.0 does not ship on macOS.
pub fn steam_path_macos(environ: &Environ) -> Option<String> {
    let candidate = posixpath::expanduser("~/Library/Application Support/Steam", environ);
    let has = |part: &str| fsx::isdir(&posixpath::join(&candidate, &[part]));
    (fsx::isdir(&candidate) && has("steamapps") && has("userdata"))
        .then(|| posixpath::normpath(&candidate))
}

// ---------------------------------------------------------------------------
// Library folders
// ---------------------------------------------------------------------------

/// `find_steam_libraries`: the Steam folder itself (when it has
/// `steamapps`), then every library listed in `steamapps/libraryfolders.vdf`
/// and in the older `config/libraryfolders.vdf`, without repeats.
pub fn find_libraries(steam_path: &str) -> Vec<String> {
    let mut libraries = Vec::new();
    if fsx::isdir(&host::join2(steam_path, "steamapps")) {
        libraries.push(steam_path.to_owned());
    }
    let mut seen: Vec<_> = libraries
        .iter()
        .map(|lib| fsx::realpath_key(&host::normpath(lib)))
        .collect();
    for vdf_path in [
        host::join(steam_path, &["steamapps", "libraryfolders.vdf"]),
        host::join(steam_path, &["config", "libraryfolders.vdf"]),
    ] {
        let Some(data) = read_vdf_file(Path::new(&vdf_path)) else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        // New layout: "libraryfolders" { "0" { "path" "..." } }; old layout
        // (`config/`, or Steam before 2021): "LibraryFolders" { "1" "..." }.
        let folders = data
            .get("libraryfolders")
            .map_or(Some(&data), VdfValue::as_map);
        let Some(folders) = folders else { continue };
        for (key, value) in folders.iter() {
            let raw = match value {
                VdfValue::Str(path) if is_ascii_number(key) => Some(path.as_str()),
                VdfValue::Map(entry) => entry.get("path").and_then(VdfValue::as_str),
                VdfValue::Str(_) => None,
            };
            let Some(raw) = raw.filter(|raw| !raw.trim().is_empty()) else {
                continue;
            };
            let lib_path = host::normpath(raw);
            let key = fsx::realpath_key(&lib_path);
            if fsx::isdir(&host::join2(&lib_path, "steamapps")) && !seen.contains(&key) {
                libraries.push(lib_path);
                seen.push(key);
            }
        }
    }
    libraries
}

// ---------------------------------------------------------------------------
// Installed games
// ---------------------------------------------------------------------------

/// One installed Steam game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamGame {
    pub app_id: String,
    /// Name from the manifest, with ™ and ® removed.
    pub name: String,
    /// Absolute install folder (`<library>/steamapps/common/<installdir>`).
    pub install_dir: String,
}

/// The installed games by `AppID`, in the order 3.x found them (its
/// `installed_steam_games_dict`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledSteamGames {
    pub games: Vec<SteamGame>,
}

impl InstalledSteamGames {
    pub fn is_empty(&self) -> bool {
        self.games.is_empty()
    }

    pub fn get(&self, app_id: &str) -> Option<&SteamGame> {
        self.games.iter().find(|game| game.app_id == app_id)
    }
}

fn is_ascii_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `find_installed_steam_games` for the given libraries: the libraries in
/// order, the manifests in folder-listing order; an `AppID` already found
/// in an earlier library is not taken again.
pub fn find_installed_games(libraries: &[String]) -> InstalledSteamGames {
    let mut found = InstalledSteamGames::default();
    for library in libraries {
        let steamapps = host::join2(library, "steamapps");
        if !fsx::isdir(&steamapps) {
            continue;
        }
        let Some(names) = fsx::listdir(&steamapps) else {
            continue;
        };
        for file_name in names {
            let is_manifest = file_name.starts_with("appmanifest_")
                && file_name.to_ascii_lowercase().ends_with(".acf");
            if !is_manifest {
                continue;
            }
            let manifest = read_vdf_file(Path::new(&host::join2(&steamapps, &file_name)));
            if let Some(game) = manifest
                .as_ref()
                .and_then(|data| read_app_manifest(data, &steamapps))
                && found.get(&game.app_id).is_none()
            {
                found.games.push(game);
            }
        }
    }
    found
}

/// `StateFlags` bits that mean the game's files are there: fully installed,
/// update required, update started.
const INSTALLED_FLAGS: u64 = 4 | 2 | 1024;

/// One `appmanifest_<id>.acf`: the game, or `None` when the manifest is
/// incomplete, the game is not installed or is not a game.
fn read_app_manifest(data: &crate::vdf::VdfMap, steamapps: &str) -> Option<SteamGame> {
    let state = data.get("AppState")?.as_map()?;
    let text_of = |key: &str| state.get(key).and_then(VdfValue::as_str);
    let app_id = text_of("appid").filter(|id| is_ascii_number(id))?;
    let install_dir_relative = text_of("installdir")?;
    let raw_name = text_of("name")?;
    let flags: u64 = text_of("StateFlags")?.trim().parse().ok()?;
    let install_dir = host::normpath(&host::join(steamapps, &["common", install_dir_relative]));
    let name = raw_name.replace(['™', '®'], "").trim().to_owned();
    let installed = flags & INSTALLED_FLAGS != 0 && fsx::isdir(&install_dir);
    (installed && !is_blacklisted_app(app_id, &name)).then(|| SteamGame {
        app_id: app_id.to_owned(),
        name,
        install_dir,
    })
}

/// `_get_steam_game_details`: name and install folder of an installed game,
/// `None` when it is not installed (or nothing is known about Steam).
pub fn game_details<'a>(games: &'a InstalledSteamGames, app_id: &str) -> Option<&'a SteamGame> {
    games.get(app_id)
}

// ---------------------------------------------------------------------------
// User folders
// ---------------------------------------------------------------------------

/// One `userdata/<SteamID3>` folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SteamUser {
    pub id3: String,
    /// Latest modification time (seconds since 1970) of
    /// `config/localconfig.vdf` and of the folder; 0 when unknown.
    /// 3.x also kept it as text (`%d/%m/%Y %H:%M`); formatting dates is
    /// the interface's job in 4.0.
    pub mtime: f64,
    /// Persona name from `config/loginusers.vdf`, else `ID: <id3>`.
    pub display_name: String,
}

/// `find_steam_userdata_info`.
#[derive(Debug, Clone, PartialEq)]
pub struct SteamUserdata {
    pub userdata_path: String,
    /// The most recently used `SteamID3` (`None` when every time is 0).
    pub likely_id: Option<String>,
    /// Users in folder-listing order.
    pub users: Vec<SteamUser>,
}

/// `find_steam_userdata_info` for a Steam folder: `None` when it has no
/// `userdata` folder or the folder cannot be listed.
pub fn find_userdata(steam_path: &str) -> Option<SteamUserdata> {
    let userdata_path = host::join2(steam_path, "userdata");
    if !fsx::isdir(&userdata_path) {
        return None;
    }
    let persona_names = read_login_users(steam_path);
    let mut users = Vec::new();
    let mut likely_id = None;
    let mut latest = 0.0;
    for entry in fsx::listdir(&userdata_path)? {
        let user_path = host::join2(&userdata_path, &entry);
        if !(is_ascii_number(&entry) && entry != "0" && fsx::isdir(&user_path)) {
            continue;
        }
        let user = read_user_folder(&entry, &user_path, &persona_names);
        if user.mtime > latest {
            latest = user.mtime;
            likely_id = Some(entry.clone());
        }
        users.push(user);
    }
    Some(SteamUserdata {
        userdata_path,
        likely_id,
        users,
    })
}

/// `_read_login_users`: `SteamID64` to persona name.
fn read_login_users(steam_path: &str) -> Vec<(String, String)> {
    let path = host::join(steam_path, &["config", "loginusers.vdf"]);
    let Some(data) = read_vdf_file(Path::new(&path)) else {
        return Vec::new();
    };
    let Some(users) = data.get("users").and_then(VdfValue::as_map) else {
        return Vec::new();
    };
    users
        .iter()
        .filter_map(|(id64, user)| {
            let name = user.as_map()?.get("PersonaName")?.as_str()?;
            Some((id64.to_owned(), name.to_owned()))
        })
        .collect()
}

fn read_user_folder(entry: &str, user_path: &str, persona_names: &[(String, String)]) -> SteamUser {
    let mut display_name = format!("ID: {entry}");
    if let Ok(id3) = entry.parse::<u64>() {
        let id64 = (u128::from(id3) + u128::from(STEAM_ID64_BASE)).to_string();
        if let Some((_, name)) = persona_names.iter().find(|(id, _)| *id == id64) {
            display_name.clone_from(name);
        }
    }
    let mut mtime = 0.0;
    for check in [
        host::join(user_path, &["config", "localconfig.vdf"]),
        user_path.to_owned(),
    ] {
        if let Some(seconds) = modified_seconds(&check)
            && seconds > mtime
        {
            mtime = seconds;
        }
    }
    SteamUser {
        id3: entry.to_owned(),
        mtime,
        display_name,
    }
}

/// `os.path.getmtime`.
fn modified_seconds(path: &str) -> Option<f64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(match modified.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => after.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    })
}

/// The library folders and installed games for a known Steam folder; what
/// 3.x computed at start-up for `installed_steam_games_dict`.
pub fn installed_games_for(steam_path: Option<&str>) -> InstalledSteamGames {
    steam_path.map_or_else(InstalledSteamGames::default, |path| {
        find_installed_games(&find_libraries(path))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blacklist() {
        assert!(is_blacklisted_app("228980", "Anything"));
        assert!(is_blacklisted_app("1", "Steam Linux Runtime 3.0"));
        assert!(is_blacklisted_app("1", "SteamVR Runtime"));
        assert!(is_blacklisted_app("1", "Palworld Dedicated Server"));
        assert!(!is_blacklisted_app("70", "Half-Life"));
    }

    #[test]
    fn registry_order() {
        let dir = tempfile::tempdir().expect("temp dir");
        let steam = dir.path().join("Steam");
        std::fs::create_dir(&steam).expect("mkdir");
        let missing = dir.path().join("Gone").to_string_lossy().into_owned();
        let good = SteamRegistryKey {
            steam_path: Some(steam.to_string_lossy().replace('\\', "/")),
            install_path: None,
        };
        let stale_first = SteamRegistryKey {
            steam_path: Some(missing),
            install_path: good.steam_path.clone(),
        };
        let expected = ntpath::normpath(&steam.to_string_lossy());
        if cfg!(windows) {
            assert_eq!(
                steam_path_windows(Some(&good), None),
                Some(expected.clone())
            );
            assert_eq!(
                steam_path_windows(Some(&stale_first), None),
                Some(expected.clone())
            );
            assert_eq!(steam_path_windows(None, Some(&good)), Some(expected));
            assert_eq!(steam_path_windows(None, None), None);
        }
    }

    /// A non-text `SteamPath` is `None` here; 3.x gave up on the whole
    /// hive, 4.0 tries `InstallPath` next.
    #[test]
    fn differs_from_3x_non_text_registry_value_is_skipped() {
        let dir = tempfile::tempdir().expect("temp dir");
        let key = SteamRegistryKey {
            steam_path: None,
            install_path: Some(dir.path().to_string_lossy().into_owned()),
        };
        if cfg!(windows) {
            assert!(steam_path_windows(Some(&key), None).is_some());
        }
    }

    fn manifest(app_id: &str, flags: &str) -> String {
        format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\t\"{app_id}\"\n\t\"name\"\t\t\"Game {app_id}™\"\n\t\"installdir\"\t\t\"Game{app_id}\"\n\t\"StateFlags\"\t\t\"{flags}\"\n}}\n"
        )
    }

    fn library_with(manifests: &[(&str, &str, bool)]) -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().expect("temp dir");
        let steamapps = dir.path().join("steamapps");
        for (app_id, text, with_folder) in manifests {
            std::fs::create_dir_all(steamapps.join("common")).expect("mkdir");
            std::fs::write(steamapps.join(format!("appmanifest_{app_id}.acf")), text)
                .expect("write");
            if *with_folder {
                std::fs::create_dir(steamapps.join("common").join(format!("Game{app_id}")))
                    .expect("mkdir");
            }
        }
        let library = dir.path().to_string_lossy().into_owned();
        (dir, library)
    }

    fn names(found: &InstalledSteamGames) -> Vec<&str> {
        found.games.iter().map(|game| game.name.as_str()).collect()
    }

    #[test]
    fn installed_games_follow_the_state_flags_bits() {
        let (_dir, library) = library_with(&[
            ("10", &manifest("10", "4"), true),
            ("20", &manifest("20", "6"), true),
            ("30", &manifest("30", "1026"), true),
            ("40", &manifest("40", "2"), true),
            ("50", &manifest("50", "1"), true),
            ("60", &manifest("60", "4"), false),
            ("70", &manifest("70", "1030"), true),
        ]);
        let games = find_installed_games(&[library]);
        let mut found = names(&games);
        found.sort_unstable();
        assert_eq!(
            found,
            ["Game 10", "Game 20", "Game 30", "Game 40", "Game 70"]
        );
    }

    /// 3.x stopped reading the library at a manifest with a bad
    /// `StateFlags`; 4.0 skips that manifest alone.
    #[test]
    fn differs_from_3x_bad_manifest_skips_only_itself() {
        let (_dir, library) = library_with(&[
            ("10", &manifest("10", "four"), true),
            ("20", &manifest("20", "4"), true),
            ("30", "\"AppState\" \"text\"", true),
            ("40", "not a manifest {", true),
        ]);
        let games = find_installed_games(&[library]);
        assert_eq!(names(&games), ["Game 20"]);
    }

    /// 3.x skipped `appmanifest_<id>.ACF`; Windows file names ignore case.
    #[test]
    fn differs_from_3x_manifest_extension_ignores_case() {
        let (dir, library) = library_with(&[("10", &manifest("10", "4"), true)]);
        let steamapps = dir.path().join("steamapps");
        std::fs::rename(
            steamapps.join("appmanifest_10.acf"),
            steamapps.join("appmanifest_10.ACF"),
        )
        .expect("rename");
        let games = find_installed_games(&[library]);
        assert_eq!(names(&games), ["Game 10"]);
    }

    #[test]
    fn library_folders_both_layouts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let steam = dir.path().join("Steam");
        std::fs::create_dir_all(steam.join("steamapps")).expect("mkdir");
        std::fs::create_dir_all(steam.join("config")).expect("mkdir");
        // Steam writes paths with doubled backslashes inside quotes.
        let library = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.join("steamapps")).expect("mkdir");
            path.to_string_lossy().replace('\\', "\\\\")
        };
        let (new_layout, old_layout) = (library("New"), library("Old"));
        std::fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{new_layout}\"\n\t}}\n}}\n"
            ),
        )
        .expect("write");
        std::fs::write(
            steam.join("config").join("libraryfolders.vdf"),
            format!(
                "\"LibraryFolders\"\n{{\n\t\"1\"\t\t\"{old_layout}\"\n\t\"2\"\t\t\"{new_layout}\"\n}}\n"
            ),
        )
        .expect("write");
        let libraries = find_libraries(&steam.to_string_lossy());
        let ends: Vec<_> = libraries
            .iter()
            .map(|lib| lib.rsplit(['/', '\\']).next().unwrap_or_default())
            .collect();
        assert_eq!(ends, ["Steam", "New", "Old"]);
    }
}
